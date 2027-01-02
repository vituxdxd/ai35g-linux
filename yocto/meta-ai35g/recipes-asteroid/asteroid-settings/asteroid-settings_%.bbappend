# ai35g: show maintainer, SoC, CPU and GPU in the About page
FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
SRC_URI += "file://0001-about-show-maintainer-soc-processor-gpu.patch"
SRC_URI += "file://0002-display-add-aod-schedule.patch"
SRC_URI += "file://0003-display-add-auto-screen-off.patch"
SRC_URI += "file://0004-ai35g-battery-page.patch"
SRC_URI += "file://0005-ai35g-ssh-settings.patch"
