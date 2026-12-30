Português (BR) | [English](en/INSTALL-TWRP.md)

# Instalação pelo TWRP

Este tutorial parte do ponto em que o seu Microwear ULTRA Ai 3 5G (`SC9832E/SL8541E`) já está com o TWRP instalado e o `adb` funcionando no computador. A instalação troca apenas a partição `boot` (`p32`) e coloca a imagem do sistema (`asteroidos.ext4`) dentro de `userdata` (`p38`). Se você guardar o backup antes, dá para voltar ao Android original quando quiser.

## O que você precisa

No computador, instale `adb`, `zstd` e `sha256sum`. Os três arquivos esperados para a instalação são:

- `asteroid-boot.img.zst`
- `asteroidos.ext4.zst`
- `SHA256SUMS`

Importante: a aba Releases deste repositório ainda não tem imagens `.zst` publicadas. Enquanto elas não saem, você precisa compilar o kernel e o rootfs usando a camada em [yocto/README.md](../yocto/README.md) e os patches em `patches/`, empacotando o boot com `scripts/pack_k74.py`. Assim que houver release publicada, baixe os três arquivos de lá.

Não siga este guia em outro modelo de smartwatch ou revisão de placa sem conferir antes o mapa de partições em `/sys/class/block/mmcblk0p*/uevent`.

## Por que os firmwares proprietários não estão no repositório

Wi-Fi, Bluetooth, GPS e o co-processador Cortex-M4 de energia usam binários proprietários da UNISOC (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys`). Eles ficam fora do git e das Releases por dois motivos práticos: direito autoral do fabricante e compatibilidade entre lotes de hardware com calibrações distintas.

Você não precisa extrair nada à mão. Tudo é lido direto do próprio relógio:

- No primeiro boot, `ai35g-extract-fw.service` roda `scripts/ai35g-extract-fw.sh`, lê em modo somente leitura três partições da eMMC e grava os arquivos em `/lib/firmware/`:
  - `/dev/mmcblk0p25` gera `wcnmodem.bin` (1504 KiB)
  - `/dev/mmcblk0p23` gera `gpsgl.bin` (600 KiB)
  - `/dev/mmcblk0p24` gera `gpsbd.bin` (600 KiB)
- Em todo boot, `ai35g-pmsys-load.service` roda `ai35g-pmsys-load.py` (após `ai35g-wcn-init.service`), lê o firmware `pm_sys` direto de `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) antes do rodapé `AVB0` e carrega na IRAM do Cortex-M4 (`0x50800000`). O serviço só troca `/sys/power/mem_sleep` para `deep` depois que o CM4 responde pronto (`cm4_sts & 2` e `sp_dslp_ena & 1`). Nota: o ajuste de boot a frio (`AON_EB1 BIT(22)` e `AON_EB2 BIT(14)`) ainda precisa ser confirmado após um reboot completo pelo botão Power.

O `ai35g-extract-fw.sh` não altera as partições originais e pula qualquer arquivo que já exista em `/lib/firmware/`.

## Passo 1: conferir e descompactar os arquivos

Na pasta com os artefatos da release (ou da sua build):

```sh
sha256sum -c SHA256SUMS
zstd -d asteroid-boot.img.zst
zstd -d asteroidos.ext4.zst
```

Se algum hash falhar, pare e baixe ou gere o arquivo novamente antes de gravar qualquer coisa.

## Passo 2: entrar no TWRP

Com o relógio ligado no Android (ou em uma build antiga do AsteroidOS) e plugado no USB, rode:

```sh
./scripts/force-twrp.sh
```

O script confere se `/dev/mmcblk0p4` é mesmo a partição `misc`, grava `boot-recovery` no bloco BCB e reinicia para o recovery. Não exige nenhum arquivo binário pronto. Se houver mais de um aparelho Android conectado, passe `--serial <id>`.

Se o aparelho não estiver subindo o ADB, o script gera um `misc-recovery.bin` de 2048 bytes e imprime o comando do `spd_dump`:

```sh
./scripts/force-twrp.sh --mode spd --fdl1 /caminho/fdl1.bin --fdl2 /caminho/fdl2.bin
```

Para sair de um loop que cai sempre no TWRP, limpe o BCB:

```sh
./scripts/force-twrp.sh --clear
```

## Passo 3: fazer backup da partição boot

Dentro do TWRP, confira pelo `adb shell` se o mapa de partições bate (`boot` em `p32`, `misc` em `p4`, `pm_sys` em `p31`, `userdata` em `p38`) e salve o `boot` original no computador:

```sh
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p32/uevent /sys/class/block/mmcblk0p31/uevent /sys/class/block/mmcblk0p4/uevent /sys/class/block/mmcblk0p38/uevent'
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 2>/dev/null' > boot-android-backup.img
sha256sum boot-android-backup.img
```

Guarde `boot-android-backup.img` fora da pasta temporária. Nunca grave nem apague `recovery`, `uboot`, `vbmeta`, `prodnv`, `l_fixnv`, `pm_sys`, `logo` ou `fbootlogo`.

## Passo 4: copiar o rootfs e gravar o kernel

O `initramfs` procura `/sdcard/media/0/asteroidos.ext4` primeiro e, se não achar, tenta `/sdcard/asteroidos.ext4`. Envie a imagem:

```sh
adb shell 'mkdir -p /sdcard/media/0'
adb push asteroidos.ext4 /sdcard/media/0/asteroidos.ext4
```

Agora envie e grave `asteroid-boot.img` na `mmcblk0p32`. Não use `conv=fsync` no BusyBox do TWRP porque essa opção costuma dar erro nessa versão; rode `sync` logo depois e leia a partição de volta para conferir o SHA-256:

```sh
adb push asteroid-boot.img /tmp/asteroid-boot.img
adb shell 'dd if=/tmp/asteroid-boot.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'SIZE=$(stat -c%s /tmp/asteroid-boot.img); head -c "$SIZE" /dev/mmcblk0p32 2>/dev/null | sha256sum'
sha256sum asteroid-boot.img
```

Se o `head` do BusyBox recusar `-c`, compare os primeiros 35 MiB com `dd`:

```sh
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 count=35 2>/dev/null | sha256sum'
adb shell 'dd if=/tmp/asteroid-boot.img bs=1048576 count=35 2>/dev/null | sha256sum'
```

Dica prática: se algum dia você copiar binários ou units systemd manualmente dentro do TWRP, lembre que esse BusyBox não tem o comando `install`; use `cp` e `chmod`.

## Passo 5: reiniciar (watchdog opcional para testes)

Em boots normais, o `initramfs` desativa o watchdog `/wd` para evitar que o relógio reinicie sozinho para o TWRP depois de dormir. Quando quiser testar um kernel novo com rede de segurança, ative o `/wd` de 120 segundos criando `/sdcard/.ai35g-test-boot` antes do reboot:

```sh
./scripts/force-twrp.sh --clear --no-reboot
adb shell 'touch /sdcard/.ai35g-test-boot && rm -f /sdcard/adb_ok && sync'
adb reboot
```

Quando o sistema subir em `adb devices` (leva entre 17 e 25 segundos), desarme o watchdog e remova o flag para os próximos boots voltarem ao normal:

```sh
adb shell 'touch /mnt/sdcard/adb_ok && rm -f /mnt/sdcard/.ai35g-test-boot && sync'
```

Se não quiser usar o watchdog, basta limpar o BCB (`./scripts/force-twrp.sh --clear --no-reboot`) e rodar `adb reboot`.

## Primeiro boot

Duas coisas acontecem na primeira inicialização:

- `ai35g-extract-fw.service` copia `wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` das partições locais para `/lib/firmware/` (menos de um segundo, roda uma única vez). Para confirmar: `ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin`.
- `ai35g-tuning.service` ajusta `schedutil/rate_limit_us=20000`, garante `power_allocator` nas zonas térmicas e sobe `zram0` com 512 MiB em LZ4.
- O assistente inicial do AsteroidOS pede idioma, fuso horário, hora e data. Se preferir pular direto para a watchface via `adb`:

```sh
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus dconf write /org/asteroidos/launcher/firstRunDone true"'
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart asteroid-launcher.service"'
```

Para sincronizar o relógio pela rede, o `systemd-timesyncd` e o ConnMan usam `pool.ntp.org`. Se estiver sem Wi-Fi, ajuste manualmente e grave UTC no RTC:

```sh
adb shell 'date -s "2026-12-29 20:00:00" && hwclock -u -w && echo 0 > /var/cache/swclock-offset/offset-storage'
```

## Wi-Fi, AOD e vídeo por hardware

O Wi-Fi se conecta pelo ConnMan (as credenciais ficam somente em `/var/lib/connman/` no relógio):

```sh
adb shell 'connmanctl enable wifi && connmanctl scan wifi && connmanctl services'
adb shell 'connmanctl agent on && connmanctl connect <servico_wifi>'
```

O agendamento do Always-On Display (AOD) fica em Settings, dentro de Display, e permite restringir o AOD a uma janela de horário (por exemplo, só à noite).

Para vídeo H.264 com decodificação por hardware (VSP V4L2), use `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy --ao=pulse`. Até 720p roda sem perda de frames.

## Voltar para o Android

Entre no TWRP (`./scripts/force-twrp.sh`) e restaure o backup da partição `boot`:

```sh
adb push boot-android-backup.img /tmp/boot-android-backup.img
adb shell 'dd if=/tmp/boot-android-backup.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'rm -f /sdcard/media/0/asteroidos.ext4 /sdcard/adb_ok && sync'
adb reboot
```
