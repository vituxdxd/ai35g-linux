SUMMARY = "Watch-adapted Servo browser wrapper and YouTube GStreamer bridge for AI35G"
LICENSE = "MIT"
LIC_FILES_CHKSUM = "file://${COREBASE}/meta/COPYING.MIT;md5=3da9cfbcb788c80a0384361b4de20420"

PACKAGE_ARCH = "${MACHINE_ARCH}"
INHIBIT_PACKAGE_STRIP = "1"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INSANE_SKIP:${PN} = "already-stripped ldflags"

SRC_URI = " \
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-browser \
    file:///srv/ai35g/downloads/ai35g-extras/yt-dlp \
    file://servo-prefs.json \
    file://watch.css \
    file://ai35g-toolbar.user.js \
    file://ai35g-browser.desktop \
    file://ai35g-browser.svg \
"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "servo-bin python3-modules gstreamer1.0-libav curl ca-certificates"

do_configure[noexec] = "1"
do_compile[noexec] = "1"

do_install() {
    install -d ${D}${bindir} \
               ${D}${sysconfdir}/ai35g-browser/userscripts \
               ${D}${datadir}/applications \
               ${D}${datadir}/icons/hicolor/scalable/apps \
               ${D}${datadir}/icons/asteroid

    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-browser ${D}${bindir}/ai35g-browser
    install -m 0755 ${UNPACKDIR}/srv/ai35g/downloads/ai35g-extras/yt-dlp ${D}${bindir}/yt-dlp
    install -m 0644 ${UNPACKDIR}/servo-prefs.json ${D}${sysconfdir}/ai35g-browser/servo-prefs.json
    install -m 0644 ${UNPACKDIR}/watch.css ${D}${sysconfdir}/ai35g-browser/watch.css
    install -m 0644 ${UNPACKDIR}/ai35g-toolbar.user.js ${D}${sysconfdir}/ai35g-browser/userscripts/ai35g-toolbar.user.js
    install -m 0644 ${UNPACKDIR}/ai35g-browser.desktop ${D}${datadir}/applications/ai35g-browser.desktop
    install -m 0644 ${UNPACKDIR}/ai35g-browser.svg ${D}${datadir}/icons/hicolor/scalable/apps/ai35g-browser.svg
    install -m 0644 ${UNPACKDIR}/ai35g-browser.svg ${D}${datadir}/icons/asteroid/ai35g-browser.svg
}

FILES:${PN} = " \
    ${bindir}/* \
    ${sysconfdir}/ai35g-browser/* \
    ${datadir}/applications/ai35g-browser.desktop \
    ${datadir}/icons/hicolor/scalable/apps/ai35g-browser.svg \
    ${datadir}/icons/asteroid/ai35g-browser.svg \
"
