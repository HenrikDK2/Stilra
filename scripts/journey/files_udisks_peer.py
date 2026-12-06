"""Provide a private UDisks peer for the Files removable-device journey."""

import sys
from contextlib import closing

from jeepney import HeaderFields, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection


def udisks(address):
    service = "org.freedesktop.UDisks2"
    drive = "/org/freedesktop/UDisks2/drives/Journey"
    block = "/org/freedesktop/UDisks2/block_devices/journey"
    capacity = ("t", 1024**3)
    objects = {
        drive: {
            service + ".Drive": {
                "Model": ("s", "Journey USB"),
                "Removable": ("b", True),
                "Size": capacity,
                "CanPowerOff": ("b", True),
                "MediaAvailable": ("b", True),
                "Optical": ("b", False),
            },
        },
        block: {
            service + ".Block": {
                "Drive": ("o", drive),
                "DeviceNumber": ("t", 0x801),
                "IdLabel": ("s", "Journey USB"),
                "Size": capacity,
                "HintSystem": ("b", False),
            },
            service + ".Filesystem": {"MountPoints": ("aay", [])},
        },
    }

    with closing(open_dbus_connection(address)) as connection:
        assert connection.send_and_get_reply(message_bus.RequestName(service, 4)).body == (1,)
        print("ready", flush=True)

        while True:
            message = connection.receive()

            if message.header.fields.get(HeaderFields.member) == "GetManagedObjects":
                connection.send(new_method_return(message, "a{oa{sa{sv}}}", (objects,)))


if __name__ == "__main__":
    udisks(sys.argv[1])
