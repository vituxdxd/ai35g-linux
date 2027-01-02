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
    file:///srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-localed \
    file:///srv/ai35g/updater/target/aarch64-unknown-linux-gnu/release/ai35g-updaterd \
    file:///srv/ai35g/updater/target/aarch64-unknown-linux-gnu/release/ai35g-updater \
    file:///srv/ai35g/single-instance/target/aarch64-unknown-linux-gnu/release/libsingle_instance.so \
    file:///srv/ai35g/apps/ai35g-top/target/aarch64-unknown-linux-gnu/release/ai35g-top \
    file:///srv/ai35g/apps/ai35g-media/target/aarch64-unknown-linux-gnu/release/ai35g-media \
    file:///srv/ai35g/apps/ai35g-updates/target/aarch64-unknown-linux-gnu/release/ai35g-updates \
    file://ai35g-propd.service \
    file://ai35g-powerd.service \
    file://ai35g-crownd.service \
    file://ai35g-sensord.service \
    file://ai35g-shutdown-order.conf \
    file://ai35g-shutdown-guard.service \
    file://ai35g-migrate-user-data.service \
    file://ai35g-migrate-user-data.py \
    file://ai35g-ssh \
    file://ai35g-ssh.sudoers \
    file://ai35g-localed.service \
    file://ai35g-updaterd.service \
    file://ai35g-boot-ok.service \
    file://ai35g-boot-ok.sh \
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
    file://config.json \
    file://release.pub \
    file://ai35g-version \
    file://ai35g-top.svg \
    file://ai35g-media.svg \
    file://ai35g-updates.desktop \
    file://ai35g-updates.svg \
    file://mpv.desktop \
    file://htop.desktop \
"
S = "${UNPACKDIR}"

SYSTEMD_SERVICE:${PN} = " \
    ai35g-migrate-user-data.service \
    ai35g-shutdown-guard.service \
    ai35g-powerd.service \
    ai35g-crownd.service \
    ai35g-localed.service \
    ai35g-updaterd.service \
    ai35g-boot-ok.service \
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
    install -d ${D}${bindir} ${D}${libexecdir} ${D}${systemd_system_unitdir} \
               ${D}${sysconfdir}/sudoers.d \
               ${D}${sysconfdir}/systemd/system/user@1000.service.d \
               ${D}${sysconfdir}/systemd/system/wpa_supplicant.service.d \
               ${D}${sysconfdir}/systemd/user/booster-asteroid-qt6.service.d \
               ${D}${sysconfdir}/systemd/timesyncd.conf.d \
               ${D}${sysconfdir}/systemd/journald.conf.d \
               ${D}${sysconfdir}/tmpfiles.d \
               ${D}${sysconfdir}/wpa_supplicant \
               ${D}${sysconfdir}/connman \
               ${D}${sysconfdir}/ai35g-updater \
               ${D}${datadir}/applications \
               ${D}${datadir}/icons/hicolor/scalable/apps \
               ${D}${datadir}/asteroid-launcher/applauncher \
               ${D}${nonarch_base_libdir}/firmware

    install -m 0644 ${UNPACKDIR}/ai35g-shutdown-order.conf ${D}${sysconfdir}/systemd/system/user@1000.service.d/20-ai35g-shutdown.conf
    install -m 0755 ${UNPACKDIR}/ai35g-ssh ${D}${libexecdir}/ai35g-ssh
    install -m 0440 ${UNPACKDIR}/ai35g-ssh.sudoers ${D}${sysconfdir}/sudoers.d/ai35g-ssh

    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-propd ${D}${bindir}/ai35g-propd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-powerd ${D}${bindir}/ai35g-powerd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-crownd ${D}${bindir}/ai35g-crownd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-sensord ${D}${bindir}/ai35g-sensord
    install -m 0755 ${UNPACKDIR}/srv/ai35g/rust_daemons/target/aarch64-unknown-linux-gnu/release/ai35g-localed ${D}${bindir}/ai35g-localed
    install -m 0755 ${UNPACKDIR}/srv/ai35g/updater/target/aarch64-unknown-linux-gnu/release/ai35g-updaterd ${D}${bindir}/ai35g-updaterd
    install -m 0755 ${UNPACKDIR}/srv/ai35g/updater/target/aarch64-unknown-linux-gnu/release/ai35g-updater ${D}${bindir}/ai35g-updater
    install -m 0755 ${UNPACKDIR}/srv/ai35g/single-instance/target/aarch64-unknown-linux-gnu/release/libsingle_instance.so ${D}${bindir}/single-instance
    install -m 0755 ${UNPACKDIR}/srv/ai35g/apps/ai35g-top/target/aarch64-unknown-linux-gnu/release/ai35g-top ${D}${bindir}/ai35g-top
    install -m 0755 ${UNPACKDIR}/srv/ai35g/apps/ai35g-media/target/aarch64-unknown-linux-gnu/release/ai35g-media ${D}${bindir}/ai35g-media
    install -m 0755 ${UNPACKDIR}/srv/ai35g/apps/ai35g-updates/target/aarch64-unknown-linux-gnu/release/ai35g-updates ${D}${bindir}/ai35g-updates
    install -m 0755 ${UNPACKDIR}/ai35g-usb-adb.sh ${D}${bindir}/ai35g-usb-adb.sh
    install -m 0755 ${UNPACKDIR}/ai35g-extract-fw.sh ${D}${bindir}/ai35g-extract-fw.sh
    install -m 0755 ${UNPACKDIR}/ai35g-pmsys-load.py ${D}${bindir}/ai35g-pmsys-load.py
    install -m 0755 ${UNPACKDIR}/ai35g-boot-ok.sh ${D}${bindir}/ai35g-boot-ok.sh
    install -m 0755 ${UNPACKDIR}/ai35g-migrate-user-data.py ${D}${bindir}/ai35g-migrate-user-data.py

    for svc in ai35g-propd.service ai35g-powerd.service ai35g-crownd.service \
               ai35g-sensord.service ai35g-shutdown-guard.service \
               ai35g-migrate-user-data.service \
               ai35g-localed.service ai35g-updaterd.service \
               ai35g-boot-ok.service \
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
    install -m 0644 ${UNPACKDIR}/config.json ${D}${sysconfdir}/ai35g-updater/config.json
    install -m 0644 ${UNPACKDIR}/release.pub ${D}${sysconfdir}/ai35g-updater/release.pub
    install -m 0644 ${UNPACKDIR}/ai35g-version ${D}${sysconfdir}/ai35g-version

    install -m 0644 ${UNPACKDIR}/ai35g-top.svg ${D}${datadir}/icons/hicolor/scalable/apps/ai35g-top.svg
    install -m 0644 ${UNPACKDIR}/ai35g-media.svg ${D}${datadir}/icons/hicolor/scalable/apps/ai35g-media.svg
    install -m 0644 ${UNPACKDIR}/ai35g-updates.desktop ${D}${datadir}/applications/ai35g-updates.desktop
    install -m 0644 ${UNPACKDIR}/ai35g-updates.svg ${D}${datadir}/icons/hicolor/scalable/apps/ai35g-updates.svg
    install -m 0644 ${UNPACKDIR}/mpv.desktop ${D}${datadir}/applications/mpv.desktop
    install -m 0644 ${UNPACKDIR}/htop.desktop ${D}${datadir}/applications/htop.desktop

    # Mask legacy usb-moded/init_gfs so ai35g-usb-adb keeps FunctionFS ADB alive reliably
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/init_gfs.service
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/usb-moded.service

    # Keep legacy android-tools-adbd masked (ai35g-usb-adb manages FunctionFS ADB)
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/android-tools-adbd.service

    # ConnMan owns networking on AI35G; networkd wait-online only delays boot
    ln -sf /dev/null ${D}${sysconfdir}/systemd/system/systemd-networkd-wait-online.service
}

RDEPENDS:${PN} += "openssh-sshd sudo python3-core python3-json python3-fcntl python3-io"
FILES:${PN} = "${libexecdir}/ai35g-ssh ${bindir}/* ${systemd_system_unitdir}/* ${sysconfdir}/* ${datadir}/applications/* ${datadir}/icons/hicolor/scalable/apps/* ${nonarch_base_libdir}/firmware/*"
