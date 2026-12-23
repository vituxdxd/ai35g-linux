FILESEXTRAPATHS:prepend := "${THISDIR}/files:"

# ai35g: keep upstream true double-tap detection instead of the AsteroidOS
# long-press emulation patch; export the activity helper used by other patches.
SRC_URI:remove = "file://0001-Double-tap-emulation-Adapts-the-state-machine-to-a-s.patch"
SRC_URI += "file://0009-ai35g-export-evin_iomon_generate_activity.patch"

# ai35g defaults: no proximity sensor, sane brightness/dim, no ALS so the
# display can always be woken by MCE from userspace.
do_install:append:ai35g() {
    f=${D}${localstatedir}/lib/mce/builtin-gconf.values
    sed -i 's#^/system/osso/dsm/display/display_brightness=.*#/system/osso/dsm/display/display_brightness=60#' "$f"
    echo >> "$f"
    cat >> "$f" <<'EOF2'
/system/osso/dsm/display/als_enabled=false
/system/osso/dsm/display/color_profile=hardcoded
/system/osso/dsm/display/display_dim_timeout=15
/system/osso/dsm/display/display_brightness_lpm=5
/system/osso/dsm/display/max_display_brightness_levels=100
/system/osso/dsm/display/wrist_sensor_available=0
/system/osso/dsm/proximity/ps_enabled=false
EOF2
}
