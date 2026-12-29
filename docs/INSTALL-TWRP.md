# Instalação pelo TWRP

Este guia parte do ponto em que o seu Microwear ULTRA Ai 3 5G (SC9832E/SL8541E) já está com o TWRP instalado e o `adb` funcionando no computador. A instalação substitui apenas a partição `boot` (`p32`) e coloca a imagem do sistema (`asteroidos.ext4`) dentro de `userdata` (`p38`). O Android original pode ser restaurado se você guardar o backup antes.

## O que você precisa

No computador, tenha `adb`, `zstd` e `sha256sum` instalados. Da página de Releases deste repositório, baixe:

- `asteroid-boot.img.zst`
- `asteroidos.ext4.zst`
- `SHA256SUMS`

Não use este guia se o seu relógio for de outro modelo ou revisão de placa sem conferir o mapa de partições em `/sys/class/block/mmcblk0p*/uevent`.

## Por que os firmwares proprietários não estão no repositório

O Wi-Fi, o Bluetooth e o GPS usam binários proprietários da UNISOC (`wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin`). Eles não vão para o GitHub por dois motivos práticos: direito autoral (redistribuir firmware de fabricante pode derrubar o repositório) e segurança de hardware (lotes diferentes do aparelho podem carregar calibrações ou versões distintas de modem).

Você não precisa extrair nada à mão. No primeiro boot, o serviço `ai35g-extract-fw.service` executa `/usr/bin/ai35g-extract-fw.sh`, lê em modo somente leitura as partições do próprio eMMC do seu relógio e grava os três arquivos em `/lib/firmware/`:

- `/dev/mmcblk0p25` gera `wcnmodem.bin` (1504 KiB)
- `/dev/mmcblk0p23` gera `gpsgl.bin` (600 KiB)
- `/dev/mmcblk0p24` gera `gpsbd.bin` (600 KiB)

O script não altera as partições originais e pula qualquer arquivo que já exista em `/lib/firmware/`. Ele também está disponível em `scripts/ai35g-extract-fw.sh` caso você queira conferir o código ou rodar manualmente.

## Passo 1: conferir e descompactar os arquivos

Na pasta onde você baixou a release:

```sh
sha256sum -c SHA256SUMS
zstd -d asteroid-boot.img.zst
zstd -d asteroidos.ext4.zst
```

Se a conferência do SHA-256 falhar, baixe o arquivo de novo antes de gravar qualquer coisa.

## Passo 2: entrar no TWRP

Com o relógio ligado no Android (ou em uma versão antiga do AsteroidOS) e conectado no USB, force o boot para o recovery usando o script do repositório:

```sh
./scripts/force-twrp.sh
```

O script verifica se `/dev/mmcblk0p4` é mesmo a partição `misc`, grava `boot-recovery` no bloco BCB e reinicia o aparelho. Nenhum arquivo binário pronto é necessário. Se você tiver mais de um dispositivo Android plugado, passe `--serial <id>`.

Se o relógio não estiver subindo o ADB, o script também gera o arquivo `misc-recovery.bin` de 2048 bytes e imprime o comando do `spd_dump`:

```sh
./scripts/force-twrp.sh --mode spd --fdl1 /caminho/fdl1.bin --fdl2 /caminho/fdl2.bin
```

E se em algum momento o aparelho ficar preso reiniciando sempre no TWRP, limpe o BCB com:

```sh
./scripts/force-twrp.sh --clear
```

## Passo 3: fazer backup antes de mexer

Dentro do TWRP, confirme pelo `adb shell` que o `boot` está mesmo em `mmcblk0p32` e copie a partição original para o computador:

```sh
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p32/uevent /sys/class/block/mmcblk0p4/uevent /sys/class/block/mmcblk0p38/uevent'
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 2>/dev/null' > boot-android-backup.img
sha256sum boot-android-backup.img
```

Guarde `boot-android-backup.img` em um lugar seguro. Nunca grave nem apague `recovery`, `uboot`, `vbmeta`, `prodnv`, `l_fixnv`, `logo` ou `fbootlogo`.

## Passo 4: enviar o rootfs e gravar o kernel

No TWRP, envie `asteroidos.ext4` para `/sdcard/media/0/` (o `initramfs` procura `/sdcard/media/0/asteroidos.ext4` primeiro e, se não achar, tenta `/sdcard/asteroidos.ext4`):

```sh
adb shell 'mkdir -p /sdcard/media/0'
adb push asteroidos.ext4 /sdcard/media/0/asteroidos.ext4
```

Agora envie e grave a imagem de boot na `mmcblk0p32`. Não use `conv=fsync` no BusyBox do TWRP porque essa versão costuma recusar a opção; use `sync` logo em seguida e confira o hash lido de volta da partição:

```sh
adb push asteroid-boot.img /tmp/asteroid-boot.img
adb shell 'dd if=/tmp/asteroid-boot.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'SIZE=$(stat -c%s /tmp/asteroid-boot.img); head -c "$SIZE" /dev/mmcblk0p32 2>/dev/null | sha256sum'
sha256sum asteroid-boot.img
```

Se o `head` do BusyBox não aceitar `-c`, compare os primeiros blocos com `dd if=/dev/mmcblk0p32 bs=1048576 count=35 2>/dev/null | sha256sum` contra o arquivo em `/tmp/asteroid-boot.img` com o mesmo `count` (o arquivo de release já vem preenchido no tamanho da partição `boot`).

## Passo 5: reiniciar (e modo watchdog opcional)

Em boots normais, o `initramfs` desliga o watchdog `/wd` para evitar reinícios inesperados para o TWRP depois de ficar parado em suspensão. Quando você quiser testar um kernel novo com rede de segurança, ative o `/wd` de 120 segundos criando `/sdcard/.ai35g-test-boot` antes de reiniciar:

```sh
./scripts/force-twrp.sh --clear --no-reboot
adb shell 'touch /sdcard/.ai35g-test-boot && rm -f /sdcard/adb_ok && sync'
adb reboot
```

Se o sistema subir e aparecer em `adb devices` (cerca de 17 a 25 segundos), desarme o watchdog e remova o flag para os próximos boots ficarem normais:

```sh
adb shell 'touch /mnt/sdcard/adb_ok && rm -f /mnt/sdcard/.ai35g-test-boot && sync'
```

Se você não criou `.ai35g-test-boot`, basta limpar o BCB (`./scripts/force-twrp.sh --clear --no-reboot`) e rodar `adb reboot`.

## Primeiro boot

No primeiro boot aparecem duas coisas esperadas:

- O serviço `ai35g-extract-fw.service` copia `wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` das partições locais para `/lib/firmware/`. Isso leva menos de um segundo e acontece uma única vez. Depois você pode conferir com `ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin`.
- O assistente inicial do AsteroidOS pede idioma, fuso horário, hora e data. Se quiser pular direto para a watchface pelo `adb`:

```sh
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus dconf write /org/asteroidos/launcher/firstRunDone true"'
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart asteroid-launcher.service"'
```

Para acertar o relógio pela internet, o sistema usa `pool.ntp.org` no `systemd-timesyncd` e no ConnMan. Assim que você conectar no Wi-Fi, a hora se ajusta sozinha. Se estiver offline, ajuste manualmente e grave em UTC no RTC:

```sh
adb shell 'date -s "2026-12-25 20:00:00" && hwclock -u -w && echo 0 > /var/cache/swclock-offset/offset-storage'
```

## Conectando Wi-Fi e usando os recursos

O Wi-Fi pode ser conectado pelo ConnMan via `adb shell` (essas credenciais ficam só em `/var/lib/connman/` no seu aparelho):

```sh
adb shell 'connmanctl enable wifi && connmanctl scan wifi && connmanctl services'
adb shell 'connmanctl agent on && connmanctl connect <servico_wifi>'
```

O agendamento do Always-On Display (AOD) fica em Settings, dentro de Display. Ele permite ligar o AOD apenas em uma janela de horário (por exemplo, de noite) para economizar bateria durante o resto do dia.

Para tocar vídeo H.264 com decodificação por hardware (VSP V4L2), use `mpv` com `--profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy --ao=pulse` (roda até 720p sem perda de frames).

## Como voltar para o Android

Entre no TWRP (`./scripts/force-twrp.sh`, ou segure o botão de energia conforme o método do recovery) e restaure o backup da partição `boot`:

```sh
adb push boot-android-backup.img /tmp/boot-android-backup.img
adb shell 'dd if=/tmp/boot-android-backup.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'rm -f /sdcard/media/0/asteroidos.ext4 /sdcard/adb_ok && sync'
adb reboot
```
