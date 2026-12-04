use super::*;
global!(wl_data_device_manager::WlDataDeviceManager);
requests!(
    wl_data_device_manager::WlDataDeviceManager,
    (),
    |_s, _obj, req, _ud, init| {
        match req {
            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                init.init(id, ());
            }
            wl_data_device_manager::Request::CreateDataSource { id } => {
                init.init(id, ());
            }
            _ => {}
        }
    }
);
requests!(wl_data_device::WlDataDevice);
requests!(wl_data_source::WlDataSource);
