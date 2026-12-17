#!/bin/sh
# Standalone Valenada setup-hotspot bring-up — the fallback the wifi-reset
# wrapper uses when the daemon is down. Same AP↔STA sequence the daemon runs
# (validated live). Preserves the saved Wi-Fi config and auto-reverts to the
# previous network after 10 minutes if re-provisioning is never completed, so
# the robot can never be stranded off the network.

MAC=$(tr -cd '0-9a-fA-F' < /sys/class/net/wlan0/address 2>/dev/null)
TAIL=$(printf '%s' "$MAC" | tail -c 4 | tr 'a-f' 'A-F')
SSID="Valenada-${TAIL:-AP}"

cat > /tmp/valenada-hostapd.conf <<EOF
interface=wlan0
ctrl_interface=/var/run/hostapd
ssid=$SSID
channel=6
hw_mode=g
ignore_broadcast_ssid=0
EOF

# Detach so it survives the dropped LAN connection.
setsid sh -c '
  killall -9 udhcpc wpa_supplicant hostapd udhcpd 2>/dev/null; sleep 1
  ifconfig wlan0 up
  ifconfig wlan0 192.168.14.1 netmask 255.255.255.0
  hostapd /tmp/valenada-hostapd.conf -B
  cp /etc/udhcpd.conf /tmp/valenada-udhcpd.conf
  touch /var/lib/misc/udhcpd.leases
  udhcpd /tmp/valenada-udhcpd.conf
  sleep 600
  if pgrep hostapd >/dev/null 2>&1; then
    killall -9 hostapd udhcpd 2>/dev/null
    ifconfig wlan0 down; ifconfig wlan0 up; iwconfig wlan0 mode Managed
    mkdir -p /var/run/wpa_supplicant
    wpa_supplicant -Dnl80211 -iwlan0 -c /etc/sysconfig/miiot/wpa_supplicant.conf -B
    udhcpc -i wlan0 -q
  fi
' >/dev/null 2>&1 &
