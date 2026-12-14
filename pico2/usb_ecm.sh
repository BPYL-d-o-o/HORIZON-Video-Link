# Sourced by /etc/init.d/S50usbdevice (bind_functions) in place of linking rndis.gs0, when installed by
# pico2/install_luckfox_rx.sh ... ecm. Makes the Luckfox's USB network a CDC ECM device instead of RNDIS:
#  - Android has no RNDIS host driver, but cdc_ether (ECM) is in its kernel; Linux takes ECM as well.
#  - host_addr has the locally-administered bit clear, so cdc_ether names the interface eth0 on Android and its
#    Ethernet service brings it up with DHCP (dnsmasq here hands out 172.32.0.101-120 for 10 min, no gateway, no
#    DNS). A PC with 172.32.0.101/16 set statically works the same way. hz_rx sends to the subnet broadcast
#    (horizon_rx.conf), so whichever device is plugged in gets the video, whatever address it has.
#    Android 9 (Samsung) still drops Wi-Fi while this Ethernet is up; newer Android may keep both.
# The stock kernel has CONFIG_USB_CONFIGFS_ECM off; usb_f_ecm.ko is built from the Luckfox SDK kernel source
# (5.10.160, same config) and loaded here.
hz_dir=/userdata/horizon_rx
hz_fn=${USB_FUNCTIONS_DIR}/ecm.usb0
grep -q '^usb_f_ecm ' /proc/modules || insmod "$hz_dir/usb_f_ecm.ko"
if [ ! -d "$hz_fn" ]; then
    # the RNDIS instance holds the name usb0 while it exists
    [ -d "${USB_FUNCTIONS_DIR}/rndis.gs0" ] && rmdir "${USB_FUNCTIONS_DIR}/rndis.gs0"
    mkdir "$hz_fn"
    echo 40:21:fe:59:6d:87 >"$hz_fn/host_addr"
    echo 1a:21:0f:f9:44:5c >"$hz_fn/dev_addr"
fi
syslink_function ecm.usb0
(
    sleep 2
    ifconfig usb0 172.32.0.94 netmask 255.255.0.0 up
    pidof dnsmasq >/dev/null || dnsmasq --conf-file=/dev/null --interface=usb0 --bind-dynamic --port=0 \
        --dhcp-range=172.32.0.101,172.32.0.120,255.255.0.0,10m --dhcp-option=3 --dhcp-option=6 \
        --dhcp-leasefile=/tmp/dnsmasq.leases --dhcp-authoritative
) </dev/null >/dev/null 2>&1 &