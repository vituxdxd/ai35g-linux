# ai35g ships a Rust GUI front-end (ai35g-media) for mpv and installs its own
# /usr/share/applications/mpv.desktop from ai35g-daemons. Remove the upstream
# desktop file from this package to avoid a file ownership conflict.
do_install:append:ai35g() {
    rm -f ${D}${datadir}/applications/mpv.desktop
}
