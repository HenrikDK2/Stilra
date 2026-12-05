/*
 * Real libpipewire video consumer for `just share-real` (scripts/share-real).
 *
 * Usage: share_real_consumer FD TARGET [X,Y ...]
 *
 * Connects through FD (from the ScreenCast portal's OpenPipeWireRemote) and
 * links to node TARGET (object.serial) like a browser would: MemFd/MemPtr
 * buffers, Header, VideoCrop and VideoDamage metas. Prints one line per event
 * on stdout:
 *
 *   format WxH fmt=<spa video format id> modifier=<0|none>
 *   frame seq=<n> pts=<ns> wake=<ns> size=<bytes> stride=<bytes> crop=x,y,w,h
 *         damage=<n> rects=x,y,w,h;... px=X,Y:RRGGBB;...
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

#include <pipewire/pipewire.h>
#include <spa/debug/types.h>
#include <spa/param/video/format-utils.h>
#include <spa/param/video/type-info.h>

#define MAX_PROBES 16
#define MAX_DAMAGE 16

struct probe {
	int x;
	int y;
};

struct consumer {
	struct pw_main_loop *loop;
	struct pw_context *context;
	struct pw_core *core;
	struct pw_stream *stream;
	struct spa_hook stream_listener;

	struct spa_video_info_raw format;
	struct probe probes[MAX_PROBES];
	int probe_count;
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

	printf("frame seq=%" PRIu64 " pts=%" PRIi64 " wake=%" PRIu64 " size=%u stride=%d",
			header ? header->seq : 0, header ? header->pts : -1, wake,
			buffer->datas[0].chunk->size, stride);

	if (header && (header->flags & SPA_META_HEADER_FLAG_CORRUPTED))
		printf(" corrupted");

	if (crop && spa_meta_region_is_valid(crop)) {
		printf(" crop=%d,%d,%u,%u", crop->region.position.x, crop->region.position.y,
				crop->region.size.width, crop->region.size.height);
		pixels += (size_t)crop->region.position.y * (size_t)stride +
			(size_t)crop->region.position.x * 4;
		size = crop->region.size;
	} else {
		printf(" crop=none");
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

	printf("\n");
	fflush(stdout);
	pw_stream_queue_buffer(self->stream, pw_buffer);
}

static void on_param_changed(void *data, uint32_t id, const struct spa_pod *param)
{
	struct consumer *self = data;
	uint8_t storage[1024];
	struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
	const struct spa_pod *params[4];
	struct spa_video_info info = { 0 };
	int32_t frame_bytes;

	if (param == NULL || id != SPA_PARAM_Format)
		return;

	if (spa_format_parse(param, &info.media_type, &info.media_subtype) < 0 ||
	    info.media_type != SPA_MEDIA_TYPE_video ||
	    info.media_subtype != SPA_MEDIA_SUBTYPE_raw)
		return;

	if (spa_format_video_raw_parse(param, &self->format) < 0)
		return;

	printf("format %ux%u fmt=%s modifier=%s\n", self->format.size.width,
			self->format.size.height,
			spa_debug_type_find_short_name(spa_type_video_format, self->format.format),
			(self->format.flags & SPA_VIDEO_FLAG_MODIFIER) ? "set" : "none");
	fflush(stdout);

	frame_bytes = (int32_t)(self->format.size.width * self->format.size.height * 4);

	params[0] = spa_pod_builder_add_object(&builder,
			SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
			SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 8),
			SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(1),
			SPA_PARAM_BUFFERS_size, SPA_POD_CHOICE_RANGE_Int(frame_bytes, 1, INT32_MAX),
			SPA_PARAM_BUFFERS_dataType,
			SPA_POD_CHOICE_FLAGS_Int((1 << SPA_DATA_MemFd) | (1 << SPA_DATA_MemPtr)));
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

	pw_stream_update_params(self->stream, params, 4);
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
	.process = on_process,
};

static void on_quit(void *data, int signal_number)
{
	struct consumer *self = data;

	pw_main_loop_quit(self->loop);
}

static const struct spa_pod *enum_format(struct spa_pod_builder *builder)
{
	return spa_pod_builder_add_object(builder,
			SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat,
			SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video),
			SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
			SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(5,
				SPA_VIDEO_FORMAT_BGRx,
				SPA_VIDEO_FORMAT_BGRx,
				SPA_VIDEO_FORMAT_BGRA,
				SPA_VIDEO_FORMAT_RGBx,
				SPA_VIDEO_FORMAT_RGBA),
			SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(
				&SPA_RECTANGLE(320, 240),
				&SPA_RECTANGLE(1, 1),
				&SPA_RECTANGLE(16384, 16384)),
			SPA_FORMAT_VIDEO_framerate, SPA_POD_CHOICE_RANGE_Fraction(
				&SPA_FRACTION(0, 1),
				&SPA_FRACTION(0, 1),
				&SPA_FRACTION(1000, 1)));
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
	const struct spa_pod *params[1];
	int fd;

	if (argc < 3 || parse_probes(&self, argc, argv) < 0) {
		fprintf(stderr, "usage: %s FD TARGET [X,Y ...]\n", argv[0]);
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

	params[0] = enum_format(&builder);

	if (pw_stream_connect(self.stream, PW_DIRECTION_INPUT, PW_ID_ANY,
			PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS,
			params, 1) < 0) {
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
