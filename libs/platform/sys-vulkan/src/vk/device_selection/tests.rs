use super::*;

#[test]
fn scanout_requires_foreign_and_copy_also_needs_host_and_sync_import() {
    for bits in 0..16 {
        let mut available = DeviceExtensions(Vec::new());
        for (bit, name) in [(1, MODIFIERS), (2, SCANOUT_EXTENSIONS[1]), (4, HOST_IMPORT)] {
            if bits & bit != 0 {
                let mut extension = ExtensionProperties::default();
                let bytes = name.to_bytes_with_nul();
                extension.extension_name[..bytes.len()].copy_from_slice(bytes);
                available.0.push(extension);
            }
        }

        let features = if bits & 8 == 0 {
            0
        } else {
            SEMAPHORE_FEATURE_IMPORTABLE
        };

        let modifiers = available.supports_all(&SCANOUT_EXTENSIONS);
        assert_eq!(modifiers, bits & 3 == 3);
        assert_eq!(available.copy_supported(features), bits == 15);
        let selected = SelectedDevice {
            modifiers,
            copy_supported: available.copy_supported(features),
            host_import: available.supports(HOST_IMPORT),
            global_priority: None,
            physical: null_mut(),
            memory_budget: None,
            family: 0,
            timestamp_bits: 0,
            timestamp_period: 0.,
            calibrated_timestamps: false,
            is_lavapipe: false,
            name: String::new(),
            driver: String::new(),
        };
        let enabled = super::super::device_extensions::enabled(&selected, false);
        for name in SCANOUT_EXTENSIONS {
            assert_eq!(enabled.contains(&name.as_ptr()), modifiers);
        }

        assert_eq!(enabled.contains(&HOST_IMPORT.as_ptr()), bits & 4 != 0);
    }
}
