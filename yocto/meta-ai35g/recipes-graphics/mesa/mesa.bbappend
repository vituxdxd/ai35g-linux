# ai35g: Mali-T820 (Midgard) via Panfrost (mainline 7.4 kernel driver)
PACKAGECONFIG:append:ai35g = " panfrost libclc"
EXTRA_OEMESON:append:ai35g = " -Dlegacy-wayland=bind-wayland-display"
