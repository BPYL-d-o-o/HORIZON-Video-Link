#!/bin/sh
# Horizon ground receiver service on a Luckfox Pico (pico2_rx / pico2_rx_flrc on SPI0, radio_firmware HZ_HOST_OUT):
# keeps hz_rx running and sending the video as RTP to the configured destinations.
#   sh /userdata/horizon_rx/service.sh start|stop|restart|status|log|run
# Started at boot by /etc/init.d/S99horizon_rx. Settings: /userdata/horizon_rx/horizon_rx.conf (HZ_RX_ARGS).
# Output goes to syslog (tag horizon_rx): `service.sh log` shows it.
set -u
export PATH=/sbin:/usr/sbin:/bin:/usr/bin
dir=/userdata/horizon_rx
pidfile=/run/horizon_rx.pid

running() {
    [ -f "$pidfile" ] || return 1
    pid=$(cat "$pidfile")
    case "$pid" in ''|*[!0-9]*) return 1;; esac
    [ -r "/proc/$pid/cmdline" ] && tr '\000' ' ' <"/proc/$pid/cmdline" | grep -Fq "$dir/service.sh run"
}

case "${1:-status}" in
start)
    running && { echo "horizon_rx already running (pid $pid)"; exit 0; }
    nohup setsid sh "$dir/service.sh" run </dev/null >/dev/null 2>&1 &
    echo $! >"$pidfile"
    sleep 1
    if running; then echo "horizon_rx started (pid $pid)"; else echo "horizon_rx failed to start"; exit 1; fi
    ;;
stop)
    if running; then
        kill -TERM "$pid"
        n=0
        while running; do
            n=$((n + 1)); [ "$n" -lt 10 ] || { echo "horizon_rx did not stop"; exit 1; }
            sleep 1
        done
    fi
    rm -f "$pidfile"
    echo "horizon_rx stopped"
    ;;
restart)
    sh "$dir/service.sh" stop
    exec sh "$dir/service.sh" start
    ;;
status)
    if running; then echo "horizon_rx running (pid $pid)"; else echo "horizon_rx stopped"; fi
    ;;
log)
    grep -h horizon_rx /var/log/messages.0 /var/log/messages 2>/dev/null | tail -n "${2:-20}"
    ;;
run)
    HZ_RX_ARGS="--spi /dev/spidev0.0 --rtp 172.32.255.255:5600"  # as horizon_rx.conf: the USB subnet broadcast
    [ -f "$dir/horizon_rx.conf" ] && . "$dir/horizon_rx.conf"
    child=
    finish() {
        trap - EXIT INT TERM
        for p in $(pidof hz_rx 2>/dev/null); do kill -TERM "$p"; done
        [ -n "$child" ] && wait "$child"
        rm -f "$pidfile"
        exit 0
    }
    trap finish EXIT INT TERM
    while [ ! -c /dev/spidev0.0 ]; do sleep 1; done
    while :; do
        # hz_rx prints the link state every 2 s: keep every 15th line in syslog (RAM: /var/log is small)
        # shellcheck disable=SC2086
        "$dir/hz_rx" $HZ_RX_ARGS 2>&1 >/dev/null | awk 'NR <= 20 || NR % 15 == 0 { print; fflush() }' |
            logger -t horizon_rx &
        child=$!
        wait "$child"
        child=
        logger -t horizon_rx "hz_rx exited, restarting in 2 s"
        sleep 2
    done
    ;;
*)
    echo "usage: $0 start|stop|restart|status|log|run"; exit 2
    ;;
esac
