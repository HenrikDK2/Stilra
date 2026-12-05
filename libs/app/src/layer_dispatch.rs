/// Forward output, layer and scale events to one LayerViews field.
/// For example, `layer_views!(State, screens)` expands to the three handlers
/// and their core Wayland dispatch implementations.
#[macro_export]
macro_rules! layer_views {
    ($state:ty, $field:ident) => {
        $crate::wl::delegate_core!($state);
        $crate::wl::delegate_outputs!($state);
        $crate::wl::delegate_layer!($state);
        $crate::wl::delegate_scaling!($state);

        impl $crate::wl::OutputHandler for $state {
            fn outputs(&mut self) -> &mut $crate::wl::Outputs {
                self.$field.outputs()
            }
            fn output_changed(&mut self, id: u32) {
                self.$field.changed(id);
            }
            fn output_removed(&mut self, id: u32) {
                self.$field.remove(id);
            }
        }
        impl $crate::wl::LayerHandler for $state {
            type Key = u32;
            fn layer_configure(&mut self, id: u32, size: $crate::Size) {
                self.$field.configure(id, size);
            }
            fn layer_closed(&mut self, id: u32) {
                self.$field.remove(id);
            }
        }
        impl $crate::wl::ScaleHandler for $state {
            type Key = u32;
            fn scale_changed(&mut self, id: u32, _: $crate::wl::Scale) {
                self.$field.scaled(id);
            }
        }
    };
}
