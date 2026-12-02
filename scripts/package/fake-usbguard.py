#!/usr/bin/python3
# A stand-in for usbguard-dbus on the bus DBUS_SYSTEM_BUS_ADDRESS names, with a few made-up devices and rules, for
# scripts/package/screenshots.sh. It answers the calls the app makes at start and keeps no state.
import sys
from gi.repository import Gio, GLib
XML = """<node>
<interface name='org.usbguard1'>
 <method name='getParameter'><arg type='s' direction='in'/><arg type='s' direction='out'/></method>
 <method name='setParameter'><arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='s' direction='out'/></method>
 <signal name='PropertyParameterChanged'><arg type='s'/><arg type='s'/><arg type='s'/></signal>
 <signal name='ExceptionMessage'><arg type='s'/><arg type='s'/><arg type='u'/></signal>
</interface>
<interface name='org.usbguard.Policy1'>
 <method name='listRules'><arg type='s' direction='in'/><arg type='a(us)' direction='out'/></method>
 <method name='appendRule'><arg type='s' direction='in'/><arg type='u' direction='in'/><arg type='b' direction='in'/><arg type='u' direction='out'/></method>
 <method name='removeRule'><arg type='u' direction='in'/></method>
</interface>
<interface name='org.usbguard.Devices1'>
 <method name='listDevices'><arg type='s' direction='in'/><arg type='a(us)' direction='out'/></method>
 <method name='applyDevicePolicy'><arg type='u' direction='in'/><arg type='u' direction='in'/><arg type='b' direction='in'/><arg type='u' direction='out'/></method>
 <signal name='DevicePresenceChanged'><arg type='u'/><arg type='u'/><arg type='u'/><arg type='s'/><arg type='a{ss}'/></signal>
 <signal name='DevicePolicyChanged'><arg type='u'/><arg type='u'/><arg type='u'/><arg type='s'/><arg type='u'/><arg type='a{ss}'/></signal>
 <signal name='DevicePolicyApplied'><arg type='u'/><arg type='u'/><arg type='s'/><arg type='u'/><arg type='a{ss}'/></signal>
</interface></node>"""
DEVICES = [
 (1, 'allow id 1d6b:0002 serial "0000:00:14.0" name "xHCI Host Controller" hash "Zx9qT2mVnQ0e1kPpLw7b3a" parent-hash "Wm1d3Rk8sT5yHj2o0xQ9vA" via-port "usb1" with-interface 09:00:00 with-connect-type ""'),
 (2, 'allow id 046d:c52b serial "" name "USB Receiver" hash "Bq7nXk3Lm9Pz1tRv5cYd2w" parent-hash "Zx9qT2mVnQ0e1kPpLw7b3a" via-port "1-2" with-interface { 03:01:01 03:01:02 03:00:00 } with-connect-type "hotplug"'),
 (3, 'allow id 8087:0033 serial "" name "AX211 Bluetooth" hash "Hn4sUe6Cf8Vb0jMq2Kp9rT" parent-hash "Zx9qT2mVnQ0e1kPpLw7b3a" via-port "1-10" with-interface { e0:01:01 e0:01:01 } with-connect-type "not used"'),
 (4, 'allow id 0bda:5634 serial "200901010001" name "Integrated Camera" hash "Gc2tYo5Ad7Ke9wNr1Ls4pB" parent-hash "Zx9qT2mVnQ0e1kPpLw7b3a" via-port "1-6" with-interface { 0e:01:00 0e:02:00 0e:02:00 0e:02:00 0e:02:00 } with-connect-type "not used"'),
 (5, 'block id 0781:5581 serial "4C530001230911117093" name "Ultra" hash "Ku8dFj1Qe3Rn6aXv0Ym7sC" parent-hash "Zx9qT2mVnQ0e1kPpLw7b3a" via-port "2-1" with-interface 08:06:50 with-connect-type "hotplug"'),
 (6, 'reject id 0e8d:2000 serial "" name "Unknown gadget" hash "Pa5vLm2Ts9Wd4cHx7Ek1nZ" parent-hash "Zx9qT2mVnQ0e1kPpLw7b3a" via-port "1-4" with-interface 03:01:02 with-connect-type "hotplug"'),
]
RULES = [
 (1, 'allow with-interface equals { 09:00:* }'),
 (2, 'allow id 046d:c52b name "USB Receiver" via-port "1-2"'),
 (3, 'allow id 8087:0033 name "AX211 Bluetooth" with-connect-type "not used"'),
 (4, 'allow id 0bda:5634 name "Integrated Camera" with-connect-type "not used"'),
 (5, 'block with-interface one-of { 08:*:* }'),
]
PARAMS = {'InsertedDevicePolicy': 'apply-policy', 'ImplicitPolicyTarget': 'block', 'PresentDevicePolicy': 'keep',
          'PresentControllerPolicy': 'keep', 'RestoreControllerDeviceState': 'false', 'DeviceManagerBackend': 'uevent',
          'AuthorizedDefault': 'none', 'IPCAllowedUsers': 'root', 'IPCAllowedGroups': 'wheel'}
def call(conn, sender, path, iface, method, params, inv):
    a = params.unpack()
    if method == 'getParameter': inv.return_value(GLib.Variant('(s)', (PARAMS.get(a[0], ''),)))
    elif method == 'setParameter': inv.return_value(GLib.Variant('(s)', ('',)))
    elif method == 'listDevices': inv.return_value(GLib.Variant('(a(us))', (DEVICES,)))
    elif method == 'listRules': inv.return_value(GLib.Variant('(a(us))', (RULES,)))
    elif method == 'applyDevicePolicy': inv.return_value(GLib.Variant('(u)', (a[0],)))
    elif method == 'appendRule': inv.return_value(GLib.Variant('(u)', (99,)))
    elif method == 'removeRule': inv.return_value(None)
    else: inv.return_dbus_error('org.freedesktop.DBus.Error.UnknownMethod', method)
def acquired(conn, name):
    node = Gio.DBusNodeInfo.new_for_xml(XML)
    for i, path in ((0, '/org/usbguard1'), (1, '/org/usbguard1/Policy'), (2, '/org/usbguard1/Devices')):
        conn.register_object(path, node.interfaces[i], call, None, None)
Gio.bus_own_name(Gio.BusType.SYSTEM, 'org.usbguard1', Gio.BusNameOwnerFlags.NONE, acquired, None, None)
GLib.MainLoop().run()
