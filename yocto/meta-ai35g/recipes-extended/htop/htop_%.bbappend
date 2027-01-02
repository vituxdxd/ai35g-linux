# ai35g replaces the console-only htop launcher entry with the Rust ai35g-top
# task manager GUI (installed by ai35g-daemons as htop.desktop).
do_install:append:ai35g() {
    rm -f ${D}${datadir}/applications/htop.desktop
}
