SUMMARY = "Prebuilt Servo 0.9.0 nightly ARM64 browser engine for AI35G"
LICENSE = "MPL-2.0"
LIC_FILES_CHKSUM = "file://${COREBASE}/meta/files/common-licenses/MPL-2.0;md5=815ca599c9df247a0c7f619bab123dad"

PACKAGE_ARCH = "${MACHINE_ARCH}"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INHIBIT_PACKAGE_STRIP = "1"
INSANE_SKIP:${PN} = "already-stripped ldflags file-rdeps"

SRC_URI = "https://github.com/servo/servo-nightly-builds/releases/download/2026-12-16/servo-aarch64-linux-gnu.tar.gz;downloadfilename=servo-aarch64-linux-gnu-2026-12-16.tar.gz"
SRC_URI[sha256sum] = "9783b58b53a2576a2bef85a44ac48413f593d5d9dbe25f50ec7678c7f913aa8e"

S = "${UNPACKDIR}/servo"

do_configure[noexec] = "1"
do_compile[noexec] = "1"

do_install() {
    install -d ${D}/opt/servo
    cp -r ${S}/resources ${D}/opt/servo/
    install -m 0755 ${S}/servoshell ${D}/opt/servo/servoshell
    ${STRIP} --strip-unneeded ${D}/opt/servo/servoshell
}

FILES:${PN} = "/opt/servo"
