"""Provide a private UDisks peer for the Files removable-device journey."""

import os
import sys
from contextlib import closing

from jeepney import DBusAddress, HeaderFields, new_method_return, new_signal
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection


def udisks(address, device, mount):
    service = "org.freedesktop.UDisks2"
    drive = "/org/freedesktop/UDisks2/drives/Journey"
    block = "/org/freedesktop/UDisks2/block_devices/journey"
    filesystem = service + ".Filesystem"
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
                "DeviceNumber": ("t", 0),
                "Device": ("ay", os.fsencode(device) + b"\x00"),
                "Id": ("s", "files-journey-device"),
                "IdLabel": ("s", "Journey USB"),
                "ReadOnly": ("b", False),
                "Size": capacity,
                "HintIgnore": ("b", False),
                "HintSystem": ("b", False),
            },
            filesystem: {"MountPoints": ("aay", [])},
        },
    }

    with closing(open_dbus_connection(address, enable_fds=True)) as connection:
        assert connection.send_and_get_reply(message_bus.RequestName(service, 4)).body == (1,)
        print("ready", flush=True)

        while True:
            message = connection.receive()

            member = message.header.fields.get(HeaderFields.member)

            if member == "GetManagedObjects":
                connection.send(new_method_return(message, "a{oa{sa{sv}}}", (objects,)))
            elif member == "OpenDevice":
                print("opened", flush=True)
                assert sys.stdin.buffer.readline() == b"go\n"

                with open(device, "r+b", buffering=0) as disk:
                    connection.send(new_method_return(message, "h", (disk.fileno(),)))
            elif member == "PowerOff":
                connection.send(new_method_return(message))
            elif member in ("Mount", "Unmount"):
                mounting = member == "Mount"
                points = [os.fsencode(mount) + b"\x00"] if mounting else []
                properties = {"MountPoints": ("aay", points)}
                objects[block][filesystem] = properties
                connection.send(
                    new_signal(
                        DBusAddress(block, interface="org.freedesktop.DBus.Properties"),
                        "PropertiesChanged",
                        "sa{sv}as",
                        (filesystem, properties, []),
                    )
                )
                reply = (
                    new_method_return(message, "s", (mount,))
                    if mounting
                    else new_method_return(message)
                )
                connection.send(reply)


if __name__ == "__main__":
    udisks(*sys.argv[1:])
