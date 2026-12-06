#include <gtk/gtk.h>

static void minimize(GtkButton *button, GtkWindow *window)
{
    (void)button;
    gtk_window_minimize(window);
}

static void activate(GtkApplication *app, gpointer data)
{
    (void)data;
    GtkWindow *window = GTK_WINDOW(gtk_application_window_new(app));
    GtkWidget *button = gtk_button_new_with_label("Minimize");

    gtk_window_set_title(window, "Journey minimize");
    g_signal_connect(button, "clicked", G_CALLBACK(minimize), window);
    gtk_window_set_child(window, button);
    gtk_window_present(window);
}

int main(int argc, char **argv)
{
    GtkApplication *app = gtk_application_new("org.stilra.JourneyMinimize", G_APPLICATION_DEFAULT_FLAGS);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    g_object_unref(app);

    return status;
}
