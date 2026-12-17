# Sourced by /etc/init.d/S50usbdevice (bind_functions) in place of linking rndis.gs0, when installed by
# pico2/install_luckfox_rx.sh. Makes the Luckfox's USB network a CDC ECM device instead of RNDIS:
#  - Android has no RNDIS host driver, but cdc_ether (ECM) is in its kernel; Linux takes ECM as well.
#  - The board's RNDIS MAC addresses are kept, with the locally-administered bit of host_addr cleared, so cdc_ether
#    names the interface eth0 on Android and its Ethernet service brings it up with DHCP (dnsmasq here hands out
#    .0.101-.0.120 of the board's /16 for 10 min, no gateway, no DNS). A PC with a static address in that /16
#    works the same way. hz_rx sends to the subnet broadcast (horizon_rx.conf), so whichever device is plugged in
#    gets the video, whatever address it has. Android 9 (Samsung) still drops Wi-Fi while this Ethernet is up;
#    Android 17 (Pixel 7) keeps both.
# The stock kernel has CONFIG_USB_CONFIGFS_ECM off: usb_f_ecm.ko is built from the Luckfox SDK by
# pico2/luckfox_modules/build_ecm.sh and loaded here.
hz_dir=/userdata/horizon_rx
hz_fn=${USB_FUNCTIONS_DIR}/ecm.usb0
hz_rn=${USB_FUNCTIONS_DIR}/rndis.gs0
grep -q '^usb_f_ecm ' /proc/modules || insmod "$hz_dir/usb_f_ecm.ko"
if [ ! -d "$hz_fn" ]; then
    hz_host=$(tr -d '\000' <"$hz_rn/host_addr" 2>/dev/null)
    hz_dev=$(tr -d '\000' <"$hz_rn/dev_addr" 2>/dev/null)
    [ -d "$hz_rn" ] && rmdir "$hz_rn"  # the RNDIS instance holds the name usb0 while it exists
    mkdir "$hz_fn"
    if [ -n "$hz_host" ]; then
        echo "$(printf '%02x' $((0x${hz_host%%:*} & 0xfc))):${hz_host#*:}" >"$hz_fn/host_addr"
    fi
    [ -n "$hz_dev" ] && echo "$hz_dev" >"$hz_fn/dev_addr"
fi
syslink_function ecm.usb0
(
    # the board's address as the stock image sets it (S99usb0config TARGET_IP; the image's default is 172.32.0.93)
    hz_ip=$(sed -n 's/^TARGET_IP="\([0-9.]*\)"/\1/p' /etc/init.d/S99usb0config 2>/dev/null)
    hz_ip=${hz_ip:-172.32.0.93}
    hz_net=${hz_ip%.*.*}
    sleep 2
    ifconfig usb0 "$hz_ip" netmask 255.255.0.0 up
    pidof dnsmasq >/dev/null || dnsmasq --conf-file=/dev/null --interface=usb0 --bind-dynamic --port=0 \
        --dhcp-range="$hz_net.0.101,$hz_net.0.120,255.255.0.0,10m" --dhcp-option=3 --dhcp-option=6 \
        --dhcp-leasefile=/tmp/dnsmasq.leases --dhcp-authoritative
) </dev/null >/dev/null 2>&1 &
