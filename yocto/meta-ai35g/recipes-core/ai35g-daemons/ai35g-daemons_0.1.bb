SUMMARY = "Native 64-bit Cortex-A53 Rust daemons and system configs for Microwear ULTRA Ai 3 5G"
LICENSE = "MIT"
LIC_FILES_CHKSUM = "file://${COREBASE}/meta/COPYING.MIT;md5=3da9cfbcb788c80a0384361b4de20420"

inherit systemd

PACKAGE_ARCH = "${MACHINE_ARCH}"
INHIBIT_PACKAGE_STRIP = "1"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INSANE_SKIP:${PN} = "already-stripped ldflags"

SRC_URI = " \
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-propd \
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-powerd \
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-crownd \
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-sensord \
    file://ai35g-propd.service \
    file://ai35g-powerd.service \
    file://ai35g-crownd.service \
    file://ai35g-sensord.service \
    file://ai35g-usb-adb.service \
    file://ai35g-extract-fw.service \
    file://ai35g-wcn-init.service \
    file://ai35g-pmsys-load.service \
    file://ai35g-pmsys-load.py \
    file://ai35g-tuning.service \
    file://ai35g-timed.conf \
    file://ai35g_wcn_cali.bin \
    file://ai35g-usb-adb.sh \
    file://ai35g-extract-fw.sh \
    file://wpa-no-p2p.conf \
    file://wpa-no-p2p.service.conf \
    file://connman-main.conf \
    file://ai35g-ntp.conf \
    file://99-ai35g-persistent.conf \
    file://booster-asteroid-qt6-restart.conf \
"
S = "${UNPACKDIR}"

SYSTEMD_SERVICE:${PN} = " \
    ai35g-powerd.service \
    ai35g-crownd.service \
    ai35g-usb-adb.service \
    ai35g-extract-fw.service \
    ai35g-wcn-init.service \
    ai35g-pmsys-load.service \
    ai35g-tuning.service \
"
SYSTEMD_AUTO_ENABLE = "enable"

do_configure[noexec] = "1"
do_compile[noexec] = "1"

do_install() {
    install -d ${D}${bindir} ${D}${systemd_system_unitdir} \
               ${D}${sysconfdir}/systemd/system/wpa_supplicant.service.d \
               ${D}${sysconfdir}/systemd/user/booster-asteroid-qt6.service.d \
               ${D}${sysconfdir}/systemd/timesyncd.conf.d \
               ${D}${sysconfdir}/systemd/journald.conf.d \
               ${D}${sysconfdir}/tmpfiles.d \
               ${D}${sysconfdir}/wpa_supplicant \
               ${D}${sysconfdir}/connman \
               ${D}${nonarch_base_libdir}/firmware

    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-propd ${D}${bindir}/ai35g-propd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-powerd ${D}${bindir}/ai35g-powerd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-crownd ${D}${bindir}/ai35g-crownd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-sensord ${D}${bindir}/ai35g-sensord
    install -m 0755 ${UNPACKDIR}/ai35g-usb-adb.sh ${D}${bindir}/ai35g-usb-adb.sh
    install -m 0755 ${UNPACKDIR}/ai35g-extract-fw.sh ${D}${bindir}/ai35g-extract-fw.sh
    install -m 0755 ${UNPACKDIR}/ai35g-pmsys-load.py ${D}${bindir}/ai35g-pmsys-load.py

    for svc in ai35g-propd.service ai35g-powerd.service ai35g-crownd.service \
               ai35g-sensord.service \
               ai35g-usb-adb.service ai35g-extract-fw.service ai35g-wcn-init.service \
               ai35g-pmsys-load.service ai35g-tuning.service; do
        install -m 0644 ${UNPACKDIR}/$svc ${D}${systemd_system_unitdir}/$svc
    done

    install -m 0644 ${UNPACKDIR}/wpa-no-p2p.conf ${D}${sysconfdir}/wpa_supplicant/no-p2p.conf
    install -m 0644 ${UNPACKDIR}/wpa-no-p2p.service.conf ${D}${sysconfdir}/systemd/system/wpa_supplicant.service.d/no-p2p.conf
    install -m 0644 ${UNPACKDIR}/connman-main.conf ${D}${sysconfdir}/connman/main.conf
    install -m 0644 ${UNPACKDIR}/ai35g-ntp.conf ${D}${sysconfdir}/systemd/timesyncd.conf.d/ai35g-ntp.conf
    install -m 0644 ${UNPACKDIR}/99-ai35g-persistent.conf ${D}${sysconfdir}/systemd/journald.conf.d/99-ai35g-persistent.conf
    install -m 0644 ${UNPACKDIR}/booster-asteroid-qt6-restart.conf ${D}${sysconfdir}/systemd/user/booster-asteroid-qt6.service.d/restart.conf
    install -m 0644 ${UNPACKDIR}/ai35g-timed.conf ${D}${sysconfdir}/tmpfiles.d/ai35g-timed.conf
    install -m 0644 ${UNPACKDIR}/ai35g_wcn_cali.bin ${D}${nonarch_base_libdir}/firmware/ai35g_wcn_cali.bin

    # Mask legacy usb-moded/init_gfs so ai35g-usb-adb keeps FunctionFS ADB alive reliably
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/init_gfs.service
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/usb-moded.service

    # Keep legacy android-tools-adbd masked (ai35g-usb-adb manages FunctionFS ADB)
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/android-tools-adbd.service
}

FILES:${PN} = "${bindir}/* ${systemd_system_unitdir}/* ${sysconfdir}/* ${nonarch_base_libdir}/firmware/*"
