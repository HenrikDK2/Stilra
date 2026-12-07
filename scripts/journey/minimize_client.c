#include <gtk/gtk.h>
#include <glib-unix.h>

static void paint(GtkCssProvider *provider, const char *color)
{
    char *style = g_strdup_printf("button { background: %s; background-image: none; }", color);
    gtk_css_provider_load_from_string(provider, style);
    g_free(style);
}

static gboolean update(gpointer data)
{
    paint(GTK_CSS_PROVIDER(data), g_getenv("WM_JOURNEY_MINIMIZE_UPDATE_COLOR"));
    return G_SOURCE_REMOVE;
}

static void minimize(GtkButton *button, GtkWindow *window)
{
    (void)button;
    gtk_window_minimize(window);
}

static void prepare_preview(GtkWindow *window, GtkWidget *button, const char *color)
{
    GdkRGBA background;

    if (g_strcmp0(g_getenv("GSK_RENDERER"), "vulkan") != 0 ||
        !gdk_rgba_parse(&background, color)) {
        return;
    }

    // Warm the actual window renderer before GTK commits its xdg-toplevel.
    gtk_widget_realize(GTK_WIDGET(window));
    GskRenderer *renderer = gtk_native_get_renderer(GTK_NATIVE(window));
    if (!GSK_IS_VULKAN_RENDERER(renderer))
        return;

    const char *text = gtk_button_get_label(GTK_BUTTON(button));
    PangoLayout *label = gtk_widget_create_pango_layout(button, text);
    GtkSnapshot *snapshot = gtk_snapshot_new();
    const graphene_rect_t bounds = GRAPHENE_RECT_INIT(0, 0, 96, 32);
    const GdkRGBA foreground = {1, 1, 1, 1};

    gtk_snapshot_append_color(snapshot, &background, &bounds);
    gtk_snapshot_append_layout(snapshot, label, &foreground);
    GskRenderNode *node = gtk_snapshot_free_to_node(snapshot);
    GdkTexture *texture = gsk_renderer_render_texture(renderer, node, &bounds);

    g_clear_object(&texture);
    gsk_render_node_unref(node);
    g_object_unref(label);
}

static void activate(GtkApplication *app, gpointer data)
{
    (void)data;
    GtkWindow *window = GTK_WINDOW(gtk_application_window_new(app));
    GtkWidget *button = gtk_button_new_with_label("Minimize");
    const char *color = g_getenv("WM_JOURNEY_MINIMIZE_COLOR");

    gtk_window_set_title(window, "Journey minimize");
    if (color) {
        GtkCssProvider *provider = gtk_css_provider_new();
        paint(provider, color);
        gtk_style_context_add_provider_for_display(
            gtk_widget_get_display(button), GTK_STYLE_PROVIDER(provider),
            GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
        if (g_getenv("WM_JOURNEY_MINIMIZE_UPDATE_COLOR")) {
            g_unix_signal_add_full(G_PRIORITY_DEFAULT, SIGUSR1, update,
                                   g_object_ref(provider), g_object_unref);
        }
        g_object_unref(provider);
    }
    g_signal_connect(button, "clicked", G_CALLBACK(minimize), window);
    gtk_window_set_child(window, button);
    if (color)
        prepare_preview(window, button, color);
    gtk_window_present(window);
}

int main(int argc, char **argv)
{
    GtkApplication *app = gtk_application_new("org.stilra.JourneyMinimize", G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    g_object_unref(app);

    return status;
}
