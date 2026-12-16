/*
 * Real libpipewire video consumer for `just share-real` (tools/dev/src/bench/share).
 *
 * Usage: share_real_consumer [--dmabuf] FD TARGET [X,Y ...]
 *
 * Connects through FD (from the ScreenCast portal's OpenPipeWireRemote) and
 * links to node TARGET (object.serial) like a browser would: MemFd/MemPtr
 * buffers, Header, VideoCrop and VideoDamage metas. With --dmabuf it offers
 * a DmaBuf pod first, like OBS: LINEAR modifier, MANDATORY | DONT_FIXATE, so
 * the producer fixates it; then the MemFd pod as fallback. DmaBuf planes are
 * mapped once per buffer and read inside DMA_BUF_IOCTL_SYNC. Prints one line
 * per event on stdout:
 *
 *   fixating                      (Format with an unfixed modifier)
 *   format WxH fmt=<spa video format id> modifier=<0x hex|none>
 *   frame seq=<n> pts=<ns> wake=<ns> size=<bytes> stride=<bytes> crop=x,y,w,h
 *         mem=<DmaBuf|MemFd|MemPtr|other> damage=<n> rects=x,y,w,h;...
 *         px=X,Y:RRGGBB;...
 *   state <name> [error]
 *
 * `wake` is CLOCK_MONOTONIC when the process callback ran; `pts` is the
 * producer's header pts (wm compose time, same clock). `px` samples each
 * X,Y argument inside the crop rectangle.
 */

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include <linux/dma-buf.h>
#include <sys/ioctl.h>
#include <sys/mman.h>

#include <pipewire/pipewire.h>
#include <spa/debug/types.h>
#include <spa/param/video/format-utils.h>
#include <spa/param/video/type-info.h>

#define MAX_PROBES 16
#define MAX_DAMAGE 16
#define DRM_FORMAT_MOD_LINEAR 0

struct probe {
	int x;
	int y;
};

struct consumer {
	int webrtc;
	int hash;
	struct pw_main_loop *loop;
	struct pw_context *context;
	struct pw_core *core;
	struct pw_stream *stream;
	struct spa_hook stream_listener;

	struct spa_video_info_raw format;
	struct probe probes[MAX_PROBES];
	int probe_count;
	/* --dmabuf: offer the DmaBuf pod first. */
	int dmabuf;
};

/* CPU mapping of one DmaBuf plane, kept in pw_buffer.user_data. */
struct plane_map {
	void *pixels;
	size_t size;
};

static uint64_t monotonic_ns(void)
{
	struct timespec now;

	clock_gettime(CLOCK_MONOTONIC, &now);

	return (uint64_t)now.tv_sec * SPA_NSEC_PER_SEC + (uint64_t)now.tv_nsec;
}

/* Bytes per pixel of the 32-bit formats a producer may offer. */
static int pixel_bytes(uint32_t format)
{
	switch (format) {
	case SPA_VIDEO_FORMAT_BGRx:
	case SPA_VIDEO_FORMAT_BGRA:
	case SPA_VIDEO_FORMAT_RGBx:
	case SPA_VIDEO_FORMAT_RGBA:
	case SPA_VIDEO_FORMAT_xRGB:
	case SPA_VIDEO_FORMAT_ARGB:
		return 4;
	default:
		return 0;
	}
}

static void print_probe(struct consumer *self, const uint8_t *pixels, int32_t stride,
		const struct spa_rectangle *size, int index)
{
	struct probe *probe = &self->probes[index];
	const uint8_t *pixel;

	if (probe->x < 0 || probe->y < 0 || (uint32_t)probe->x >= size->width ||
	    (uint32_t)probe->y >= size->height) {
		printf("%s%d,%d:out", index ? ";" : "", probe->x, probe->y);
		return;
	}

	pixel = pixels + (size_t)probe->y * (size_t)stride + (size_t)probe->x * 4;

	/* BGRx/BGRA byte order: blue, green, red. */
	printf("%s%d,%d:%02x%02x%02x", index ? ";" : "", probe->x, probe->y,
			pixel[2], pixel[1], pixel[0]);
}

static void print_damage(struct spa_buffer *buffer)
{
	struct spa_meta *meta = spa_buffer_find_meta(buffer, SPA_META_VideoDamage);
	struct spa_meta_region *region;
	int count = 0;

	if (meta == NULL) {
		printf(" damage=none");
		return;
	}

	spa_meta_for_each(region, meta) {
		if (!spa_meta_region_is_valid(region))
			break;

		count++;
	}

	printf(" damage=%d rects=", count);

	count = 0;

	spa_meta_for_each(region, meta) {
		if (!spa_meta_region_is_valid(region))
			break;

		printf("%s%d,%d,%u,%u", count ? ";" : "", region->region.position.x,
				region->region.position.y, region->region.size.width,
				region->region.size.height);
		count++;
	}
}

/* Bracket CPU reads of a DmaBuf plane (DMA_BUF_SYNC_START / _END). */
static void sync_dmabuf(struct spa_buffer *buffer, uint64_t phase)
{
	struct dma_buf_sync sync = { .flags = phase | DMA_BUF_SYNC_READ };

	if (ioctl((int)buffer->datas[0].fd, DMA_BUF_IOCTL_SYNC, &sync) < 0)
		fprintf(stderr, "DMA_BUF_IOCTL_SYNC: %s\n", strerror(errno));
}

/* Map each DmaBuf plane once, as an importer would import it once. */
static void on_add_buffer(void *data, struct pw_buffer *pw_buffer)
{
	struct spa_data *plane = &pw_buffer->buffer->datas[0];
	struct plane_map *map;

	if (plane->type != SPA_DATA_DmaBuf)
		return;

	map = calloc(1, sizeof(*map));
	map->size = plane->maxsize + plane->mapoffset;
	map->pixels = mmap(NULL, map->size, PROT_READ, MAP_SHARED, (int)plane->fd, 0);

	if (map->pixels == MAP_FAILED) {
		fprintf(stderr, "dmabuf mmap: %s\n", strerror(errno));
		map->pixels = NULL;
	} else {
		map->pixels = (uint8_t *)map->pixels + plane->mapoffset;
	}

	pw_buffer->user_data = map;
}

static void on_remove_buffer(void *data, struct pw_buffer *pw_buffer)
{
	struct spa_data *plane = &pw_buffer->buffer->datas[0];
	struct plane_map *map = pw_buffer->user_data;

	if (map == NULL)
		return;

	if (map->pixels)
		munmap((uint8_t *)map->pixels - plane->mapoffset, map->size);

	free(map);
	pw_buffer->user_data = NULL;
}

static void on_process(void *data)
{
	struct consumer *self = data;
	uint64_t wake = monotonic_ns();
	struct pw_buffer *pw_buffer = pw_stream_dequeue_buffer(self->stream);
	struct spa_buffer *buffer;
	struct spa_meta_header *header;
	struct spa_meta_region *crop;
	struct spa_rectangle size = self->format.size;
	const uint8_t *pixels;
	int32_t stride;
	int index;

	if (pw_buffer == NULL)
		return;

	buffer = pw_buffer->buffer;
	header = spa_buffer_find_meta_data(buffer, SPA_META_Header, sizeof(*header));
	crop = spa_buffer_find_meta_data(buffer, SPA_META_VideoCrop, sizeof(*crop));
	pixels = buffer->datas[0].data;
	stride = buffer->datas[0].chunk->stride;

	if (buffer->datas[0].type == SPA_DATA_DmaBuf) {
		struct plane_map *map = pw_buffer->user_data;

		pixels = map && map->pixels ? (const uint8_t *)map->pixels +
				buffer->datas[0].chunk->offset : NULL;
		sync_dmabuf(buffer, DMA_BUF_SYNC_START);
	}

	printf("frame seq=%" PRIu64 " pts=%" PRIi64 " wake=%" PRIu64 " size=%u stride=%d",
			header ? header->seq : 0, header ? header->pts : -1, wake,
			buffer->datas[0].chunk->size, stride);

	if (header && (header->flags & SPA_META_HEADER_FLAG_CORRUPTED))
		printf(" corrupted");

	printf(" mem=%s", buffer->datas[0].type == SPA_DATA_DmaBuf ? "DmaBuf" :
			buffer->datas[0].type == SPA_DATA_MemFd ? "MemFd" :
			buffer->datas[0].type == SPA_DATA_MemPtr ? "MemPtr" : "other");

	if (crop && spa_meta_region_is_valid(crop)) {
		printf(" crop=%d,%d,%u,%u", crop->region.position.x, crop->region.position.y,
				crop->region.size.width, crop->region.size.height);
		pixels += (size_t)crop->region.position.y * (size_t)stride +
			(size_t)crop->region.position.x * 4;
		size = crop->region.size;
	} else {
		printf(" crop=none");
	}

	if ((self->hash || self->webrtc) && pixels && stride > 0 && buffer->datas[0].chunk->size > 0) {
		uint32_t hash = 2166136261u;
		for (uint32_t y = 0; y < size.height; y++)
			for (uint32_t x = 0; x < size.width * 4; x++)
				hash = (hash ^ pixels[(size_t)y * stride + x]) * 16777619u;
		printf(" hash=%08x", hash);
	}
	if (self->webrtc) {
		struct spa_meta_cursor *cursor = spa_buffer_find_meta_data(buffer, SPA_META_Cursor, sizeof(*cursor));
		if (cursor && spa_meta_cursor_is_valid(cursor))
			printf(" cursor=%d,%d", cursor->position.x, cursor->position.y);
	}
	print_damage(buffer);
	printf(" px=");

	for (index = 0; index < self->probe_count; index++) {
		if (pixels == NULL || pixel_bytes(self->format.format) != 4 ||
		    buffer->datas[0].chunk->size == 0) {
			printf("%sunmapped", index ? ";" : "");
			continue;
		}

		print_probe(self, pixels, stride, &size, index);
	}

	if (buffer->datas[0].type == SPA_DATA_DmaBuf)
		sync_dmabuf(buffer, DMA_BUF_SYNC_END);

	printf("\n");
	fflush(stdout);
	pw_stream_queue_buffer(self->stream, pw_buffer);
}

static void on_param_changed(void *data, uint32_t id, const struct spa_pod *param)
{
	struct consumer *self = data;
	uint8_t storage[1024];
	struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
	const struct spa_pod *params[5];
	struct spa_video_info info = { 0 };
	const char *format_name;
	char modifier_text[24];
	int32_t frame_bytes;
	int data_types;
	int modifier;

	if (param == NULL || id != SPA_PARAM_Format)
		return;

	if (spa_format_parse(param, &info.media_type, &info.media_subtype) < 0 ||
	    info.media_type != SPA_MEDIA_TYPE_video ||
	    info.media_subtype != SPA_MEDIA_SUBTYPE_raw)
		return;

	if (spa_format_video_raw_parse(param, &self->format) < 0)
		return;

	modifier = (self->format.flags & SPA_VIDEO_FLAG_MODIFIER) != 0;

	/* The producer fixates the modifier and renegotiates; wait for that Format. */
	if (modifier && (self->format.flags & SPA_VIDEO_FLAG_MODIFIER_FIXATION_REQUIRED)) {
		printf("fixating\n");
		fflush(stdout);
		return;
	}

	if (modifier)
		snprintf(modifier_text, sizeof(modifier_text), "0x%" PRIx64, self->format.modifier);

	format_name = spa_debug_type_find_short_name(spa_type_video_format, self->format.format);
	printf("format %ux%u fmt=%s modifier=%s\n", self->format.size.width,
			self->format.size.height,
			format_name ? format_name : "unknown",
			modifier ? modifier_text : "none");
	fflush(stdout);

	frame_bytes = (int32_t)(self->format.size.width * self->format.size.height * 4);
	data_types = modifier ? 1 << SPA_DATA_DmaBuf :
			(1 << SPA_DATA_MemFd) | (1 << SPA_DATA_MemPtr);

	params[0] = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
			SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 8),
			SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(1),
			SPA_PARAM_BUFFERS_size, SPA_POD_CHOICE_RANGE_Int(frame_bytes, 1, INT32_MAX),
			SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(data_types));
	params[1] = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
			SPA_PARAM_META_type, SPA_POD_Id(SPA_META_Header),
			SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_header)));
	params[2] = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
			SPA_PARAM_META_type, SPA_POD_Id(SPA_META_VideoCrop),
			SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_region)));
	params[3] = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
			SPA_PARAM_META_type, SPA_POD_Id(SPA_META_VideoDamage),
			SPA_PARAM_META_size, SPA_POD_CHOICE_RANGE_Int(
				sizeof(struct spa_meta_region) * MAX_DAMAGE,
				sizeof(struct spa_meta_region) * 1,
				sizeof(struct spa_meta_region) * MAX_DAMAGE));

	if (self->webrtc) {
		params[4] = spa_pod_builder_add_object(&builder,
				SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
				SPA_PARAM_META_type, SPA_POD_Id(SPA_META_Cursor),
				SPA_PARAM_META_size, SPA_POD_CHOICE_RANGE_Int(65536,
					sizeof(struct spa_meta_cursor), 262144));
	}
	pw_stream_update_params(self->stream, params, self->webrtc ? 5 : 4);
}

static void on_state_changed(void *data, enum pw_stream_state old,
		enum pw_stream_state state, const char *error)
{
	struct consumer *self = data;

	printf("state %s%s%s\n", pw_stream_state_as_string(state), error ? " " : "",
			error ? error : "");
	fflush(stdout);

	if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED)
		pw_main_loop_quit(self->loop);
}

static const struct pw_stream_events stream_events = {
	PW_VERSION_STREAM_EVENTS,
	.state_changed = on_state_changed,
	.param_changed = on_param_changed,
	.add_buffer = on_add_buffer,
	.remove_buffer = on_remove_buffer,
	.process = on_process,
};

static void on_quit(void *data, int signal_number)
{
	struct consumer *self = data;

	pw_main_loop_quit(self->loop);
}

/* EnumFormat; with `modifier`, a DmaBuf pod offering LINEAR for the producer to fixate. */
static const struct spa_pod *enum_format(struct spa_pod_builder *builder, int modifier, int webrtc)
{
	struct spa_pod_frame object;
	struct spa_pod_frame choice;

	spa_pod_builder_push_object(builder, &object, SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat);
	spa_pod_builder_add(builder,
			SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video),
			SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
			0);
	if (webrtc)
		spa_pod_builder_add(builder, SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(3, SPA_VIDEO_FORMAT_BGRx, SPA_VIDEO_FORMAT_BGRx, SPA_VIDEO_FORMAT_RGBx), 0);
	else
		spa_pod_builder_add(builder, SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(5,
				SPA_VIDEO_FORMAT_BGRx,
				SPA_VIDEO_FORMAT_BGRx,
				SPA_VIDEO_FORMAT_BGRA,
				SPA_VIDEO_FORMAT_RGBx,
				SPA_VIDEO_FORMAT_RGBA), 0);
	spa_pod_builder_add(builder, SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(
				&SPA_RECTANGLE(320, 240),
				&SPA_RECTANGLE(1, 1),
				&SPA_RECTANGLE(16384, 16384)),
			SPA_FORMAT_VIDEO_framerate, SPA_POD_CHOICE_RANGE_Fraction(
				&SPA_FRACTION(0, 1),
				&SPA_FRACTION(0, 1),
				&SPA_FRACTION(webrtc ? 0 : 1000, 1)),
			0);

	if (webrtc)
		spa_pod_builder_add(builder, SPA_FORMAT_VIDEO_maxFramerate, SPA_POD_Fraction(&SPA_FRACTION(60, 1)), 0);
	if (modifier) {
		spa_pod_builder_prop(builder, SPA_FORMAT_VIDEO_modifier,
				SPA_POD_PROP_FLAG_MANDATORY | SPA_POD_PROP_FLAG_DONT_FIXATE);
		spa_pod_builder_push_choice(builder, &choice, SPA_CHOICE_Enum, 0);
		/* Default, then the alternatives. */
		spa_pod_builder_long(builder, DRM_FORMAT_MOD_LINEAR);
		spa_pod_builder_long(builder, DRM_FORMAT_MOD_LINEAR);
		spa_pod_builder_pop(builder, &choice);
	}

	return spa_pod_builder_pop(builder, &object);
}

static int parse_probes(struct consumer *self, int argc, char **argv)
{
	int index;

	for (index = 3; index < argc && self->probe_count < MAX_PROBES; index++) {
		struct probe *probe = &self->probes[self->probe_count];

		if (sscanf(argv[index], "%d,%d", &probe->x, &probe->y) != 2)
			return -EINVAL;

		self->probe_count++;
	}

	return 0;
}

int main(int argc, char **argv)
{
	struct consumer self = { 0 };
	uint8_t storage[1024];
	struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
	const struct spa_pod *params[2];
	uint32_t param_count = 0;
	int fd;

	if (argc > 1 && strcmp(argv[1], "--hash") == 0) {
		self.hash = 1;
		argv[1] = argv[0];
		argv++;
		argc--;
	}

	if (argc > 1 && (strcmp(argv[1], "--dmabuf") == 0 || strcmp(argv[1], "--webrtc") == 0)) {
		self.webrtc = strcmp(argv[1], "--webrtc") == 0;
		self.dmabuf = 1;
		argv[1] = argv[0];
		argv++;
		argc--;
	}

	if (argc < 3 || parse_probes(&self, argc, argv) < 0) {
		fprintf(stderr, "usage: %s [--hash] [--dmabuf|--webrtc] FD TARGET [X,Y ...]\n", argv[0]);
		return 2;
	}

	fd = atoi(argv[1]);
	pw_init(&argc, &argv);

	self.loop = pw_main_loop_new(NULL);
	pw_loop_add_signal(pw_main_loop_get_loop(self.loop), SIGINT, on_quit, &self);
	pw_loop_add_signal(pw_main_loop_get_loop(self.loop), SIGTERM, on_quit, &self);

	self.context = pw_context_new(pw_main_loop_get_loop(self.loop), NULL, 0);
	self.core = pw_context_connect_fd(self.context, fd, NULL, 0);

	if (self.core == NULL) {
		fprintf(stderr, "connect failed: %s\n", strerror(errno));
		return 1;
	}

	self.stream = pw_stream_new(self.core, "share-real-consumer",
			pw_properties_new(
				PW_KEY_MEDIA_TYPE, "Video",
				PW_KEY_MEDIA_CATEGORY, "Capture",
				PW_KEY_MEDIA_ROLE, "Screen",
				PW_KEY_TARGET_OBJECT, argv[2],
				NULL));
	pw_stream_add_listener(self.stream, &self.stream_listener, &stream_events, &self);

	/* DmaBuf pod first, MemFd fallback after it, as OBS orders them. */
	if (self.dmabuf)
		params[param_count++] = enum_format(&builder, 1, self.webrtc);

	params[param_count++] = enum_format(&builder, 0, self.webrtc);

	if (pw_stream_connect(self.stream, PW_DIRECTION_INPUT, PW_ID_ANY,
			PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS,
			params, param_count) < 0) {
		fprintf(stderr, "stream connect failed\n");
		return 1;
	}

	pw_main_loop_run(self.loop);

	pw_stream_destroy(self.stream);
	pw_core_disconnect(self.core);
	pw_context_destroy(self.context);
	pw_main_loop_destroy(self.loop);
	pw_deinit();

	return 0;
}
