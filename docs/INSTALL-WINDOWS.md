Português (BR) | [English](en/INSTALL-WINDOWS.md)

# Instalação no Windows com PowerShell

Este tutorial faz a mesma instalação de [INSTALL-TWRP.md](INSTALL-TWRP.md), mas adaptada para Windows 10/11 usando PowerShell (5.1 ou 7+). Ele parte do ponto em que o seu Microwear ULTRA Ai 3 5G (`SC9832E/SL8541E`) já está com o TWRP instalado e o driver USB do ADB funcionando.

A instalação troca apenas a partição `boot` (`p32`) e copia o arquivo `asteroidos.ext4` para dentro de `userdata` (`p38`). Se você salvar o backup do `boot` original antes, pode voltar ao Android quando quiser.

Não siga este guia em outro modelo de smartwatch ou revisão de placa sem conferir antes os nomes das partições em `/sys/class/block/mmcblk0p*/uevent`.

## O que você precisa no Windows

Abra o PowerShell e instale `adb` e `zstd` pelo `winget`:

```powershell
winget install --id Google.PlatformTools --exact --source winget
winget install --id Meta.Zstandard --exact --source winget
```

Feche e abra o PowerShell depois da instalação para atualizar o `PATH`. Confira se os dois comandos respondem:

```powershell
adb version
zstd --version
```

Se você não tiver o `winget` ou o `zstd` não aparecer no `PATH`, existem duas opções simples para descompactar `.zst`:

- **7-Zip (mais prático, interface gráfica):** instale a versão 24.01 ou mais nova em [7-zip.org](https://www.7-zip.org/) (ou com `winget install --id 7zip.7zip --exact --source winget`). O 7-Zip extrai arquivos `.zst` direto pelo clique direito (`7-Zip > Extrair aqui`).
- **Binário avulso do `zstd`:** baixe o `zstd-vX.Y.Z-win64.zip` em [github.com/facebook/zstd/releases](https://github.com/facebook/zstd/releases), extraia o `zstd.exe` dentro de `C:\ai35g` e rode `.\zstd.exe -d` em vez de `zstd -d`.

Se também faltar o `adb` (sem `winget`), baixe o [Android SDK Platform-Tools para Windows](https://developer.android.com/tools/releases/platform-tools), extraia a pasta e use `.\adb.exe` dentro dela (ou adicione ao `PATH`).

Se o Windows não reconhecer o relógio no `adb devices`, instale o driver USB Android (Google USB Driver) ou o driver Spreadtrum/UNISOC e troque de porta/cabo USB. No Gerenciador de Dispositivos, o aparelho não pode ficar com triângulo amarelo.

Baixe estes três arquivos da aba [Releases](https://github.com/vituxdxd/ai35g-linux/releases/latest) (versão `v2026.12.29-k7.4-v138`) e coloque todos em uma pasta simples, por exemplo `C:\ai35g`:

- `asteroid-boot.img.zst`
- `asteroidos.ext4.zst`
- `SHA256SUMS`

Entre nessa pasta no PowerShell:

```powershell
cd C:\ai35g
```

## Passo 1: conferir hashes e descompactar

No PowerShell, valide os três arquivos contra `SHA256SUMS`:

```powershell
Get-Content .\SHA256SUMS | ForEach-Object {
    if ($_ -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
        $expected = $matches[1].ToLower()
        $file = $matches[2]
        $actual = (Get-FileHash -Path $file -Algorithm SHA256).Hash.ToLower()
        if ($actual -eq $expected) {
            "OK: $file"
        } else {
            throw "FALHA NO HASH: $file (esperado $expected, obtido $actual)"
        }
    }
}
```

Se tudo imprimir `OK`, descompacte as duas imagens:

```powershell
zstd -d .\asteroid-boot.img.zst
zstd -d .\asteroidos.ext4.zst
```

Sem `zstd` no `PATH`:
- Com o `zstd.exe` copiado para `C:\ai35g`: rode `.\zstd.exe -d .\asteroid-boot.img.zst` e `.\zstd.exe -d .\asteroidos.ext4.zst`.
- Com o **7-Zip 24.01+**: clique com o botão direito em cada arquivo `.zst`, escolha `7-Zip > Extrair aqui` e confira se ficaram `asteroid-boot.img` (35 MiB) e `asteroidos.ext4` (1,25 GiB) na pasta.

Se algum hash falhar, pare e baixe o arquivo novamente antes de gravar qualquer coisa.

## Passo 2: entrar no TWRP

Se o relógio ainda não estiver no TWRP, confirme que o `adb` enxerga o aparelho (`adb devices`). Depois gere o bloco BCB de 2048 bytes (`boot-recovery`), valide `misc` em `mmcblk0p4`, grave e reinicie:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p4/uevent'
```

O comando acima precisa devolver `PARTNAME=misc`. Só então siga:

```powershell
$bcb = New-Object byte[] 2048
$cmd = [System.Text.Encoding]::ASCII.GetBytes("boot-recovery`0")
[Array]::Copy($cmd, 0, $bcb, 0, $cmd.Length)
[System.IO.File]::WriteAllBytes("$PWD\misc-recovery.bin", $bcb)

adb push .\misc-recovery.bin /tmp/misc-recovery.bin
adb shell 'dd if=/tmp/misc-recovery.bin of=/dev/mmcblk0p4 bs=2048 count=1 && sync && rm -f /tmp/misc-recovery.bin'
adb reboot
```

Se houver mais de um aparelho Android plugado, passe `-s <serial>` em cada comando `adb`. Para sair de um loop que cai sempre no TWRP, limpe o BCB:

```powershell
adb shell 'dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync'
adb reboot
```

Caso o relógio não suba `adb`, o caminho alternativo no Windows é forçar entrada no TWRP pelo `spd_dump` ou SFD Tool (gravando `misc-recovery.bin` na partição `misc` com os `fdl1`/`fdl2` do SL8541E/SC9832E).

## Passo 3: fazer backup da partição boot

Dentro do TWRP, confirme as partições principais:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p32/uevent /sys/class/block/mmcblk0p31/uevent /sys/class/block/mmcblk0p4/uevent /sys/class/block/mmcblk0p38/uevent'
```

O esperado é `boot` em `p32`, `pm_sys` em `p31`, `misc` em `p4` e `userdata` em `p38`.

Não use `adb shell "dd ..." > boot-android-backup.img` no PowerShell. O redirecionamento `>` no PowerShell 5.1 salva o arquivo em UTF-16 e o `adb shell` pode trocar `\n` por `\r\n`, corrompendo a imagem. Grave em `/tmp` dentro do relógio e puxe com `adb pull`:

```powershell
adb shell 'dd if=/dev/mmcblk0p32 of=/tmp/boot-android-backup.img bs=1048576 && sync'
adb pull /tmp/boot-android-backup.img .\boot-android-backup.img
adb shell 'rm -f /tmp/boot-android-backup.img'
Get-FileHash .\boot-android-backup.img -Algorithm SHA256
```

Guarde `boot-android-backup.img` em um lugar seguro. Nunca grave nem apague `recovery`, `uboot`, `vbmeta`, `prodnv`, `l_fixnv1`, `l_fixnv2`, `pm_sys`, `logo` ou `fbootlogo`.

## Passo 4: copiar o rootfs e gravar o kernel

O `initramfs` procura `/sdcard/media/0/asteroidos.ext4` primeiro e, se não encontrar, tenta `/sdcard/asteroidos.ext4`. Envie o arquivo (não grave em cima da partição `userdata`):

```powershell
adb shell 'mkdir -p /sdcard/media/0'
adb push .\asteroidos.ext4 /sdcard/media/0/asteroidos.ext4
```

Agora envie e grave `asteroid-boot.img` na `mmcblk0p32`. Não use `conv=fsync` porque o BusyBox do TWRP recusa essa opção; use `sync` e confira o SHA-256 lendo a partição de volta:

```powershell
adb push .\asteroid-boot.img /tmp/asteroid-boot.img
adb shell 'dd if=/tmp/asteroid-boot.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'SIZE=$(stat -c%s /tmp/asteroid-boot.img); head -c "$SIZE" /dev/mmcblk0p32 2>/dev/null | sha256sum'
(Get-FileHash .\asteroid-boot.img -Algorithm SHA256).Hash.ToLower()
```

Os dois hashes precisam ser idênticos. Se o `head` do BusyBox recusar `-c`, compare os primeiros 35 MiB com `dd`:

```powershell
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 count=35 2>/dev/null | sha256sum'
adb shell 'dd if=/tmp/asteroid-boot.img bs=1048576 count=35 2>/dev/null | sha256sum'
```

## Passo 5: reiniciar (watchdog opcional para testes)

Em boots normais, o watchdog `/wd` fica desligado para o relógio não reiniciar para o TWRP depois de dormir. Se estiver testando um kernel novo, ative o `/wd` de 120 segundos antes do reboot:

```powershell
adb shell 'dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync'
adb shell 'touch /sdcard/.ai35g-test-boot && rm -f /sdcard/adb_ok && sync'
adb reboot
```

Quando o relógio voltar no `adb devices` (entre 17 e 25 segundos), desarme o watchdog e apague o arquivo de teste:

```powershell
adb shell 'touch /mnt/sdcard/adb_ok && rm -f /mnt/sdcard/.ai35g-test-boot && sync'
```

Se não quiser usar o watchdog, basta limpar o BCB (`dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync`) e rodar `adb reboot`.

## Primeiro boot

No primeiro boot, o sistema faz a extração dos firmwares sozinho a partir das partições locais do relógio (`wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` em `/lib/firmware/`) e carrega o `pm_sys` direto de `mmcblk0p31` a cada boot.

O `ai35g-tuning.service` ajusta `schedutil/rate_limit_us=20000`, garante `power_allocator` nas zonas térmicas e ativa `zram0` de 512 MiB em LZ4.

Para confirmar que subiu tudo certo:

```powershell
adb shell 'ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin'
adb shell 'cat /sys/power/mem_sleep'
```

O `mem_sleep` deve mostrar `s2idle [deep]`.

Para conectar no Wi-Fi pelo ConnMan:

```powershell
adb shell 'connmanctl enable wifi && connmanctl scan wifi && connmanctl services'
adb shell 'connmanctl agent on && connmanctl connect <servico_wifi>'
```

Para pular o assistente inicial direto para a watchface:

```powershell
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus dconf write /org/asteroidos/launcher/firstRunDone true"'
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart asteroid-launcher.service"'
```

Para acertar a hora sem Wi-Fi:

```powershell
adb shell 'date -s "2026-12-30 12:00:00" && hwclock -u -w && echo 0 > /var/cache/swclock-offset/offset-storage'
```

## Extração e instalação manual dos firmwares (opcional)

Só precisa desta seção quem quiser guardar backup separado dos quatro binários proprietários da UNISOC (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys`) ou colocá-los manualmente no relógio. Nunca publique esses arquivos em repositórios públicos.

Confira os nomes das partições:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p23/uevent /sys/class/block/mmcblk0p24/uevent /sys/class/block/mmcblk0p25/uevent /sys/class/block/mmcblk0p31/uevent'
```

Esperado: `p23`=`gpsgl`, `p24`=`gpsbd`, `p25`=`wcnmodem`, `p31`=`pm_sys`.

Salve em `/tmp` no relógio e puxe com `adb pull` (novamente, não use `>` no PowerShell):

```powershell
New-Item -ItemType Directory -Force .\firmwares-ai35g | Out-Null

adb shell 'dd if=/dev/mmcblk0p25 of=/tmp/wcnmodem.bin bs=1024 count=1504 && dd if=/dev/mmcblk0p23 of=/tmp/gpsgl.bin bs=1024 count=600 && dd if=/dev/mmcblk0p24 of=/tmp/gpsbd.bin bs=1024 count=600 && dd if=/dev/mmcblk0p31 of=/tmp/pm_sys.img bs=1048576 && sync'

adb pull /tmp/wcnmodem.bin .\firmwares-ai35g\wcnmodem.bin
adb pull /tmp/gpsgl.bin    .\firmwares-ai35g\gpsgl.bin
adb pull /tmp/gpsbd.bin    .\firmwares-ai35g\gpsbd.bin
adb pull /tmp/pm_sys.img   .\firmwares-ai35g\pm_sys.img

adb shell 'rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /tmp/pm_sys.img'
Get-ChildItem .\firmwares-ai35g | Select-Object Name, Length
```

Os tamanhos esperados são `1540096` (`wcnmodem.bin`), `614400` (`gpsgl.bin` e `gpsbd.bin`) e `1048576` (`pm_sys.img`).

Para cortar o `pm_sys` antes do rodapé `AVB0` direto no PowerShell (sem Python):

```powershell
$raw = [System.IO.File]::ReadAllBytes("$PWD\firmwares-ai35g\pm_sys.img")
$avbOff = -1
for ($i = 0x4000; $i -le 0xEC00 - 4; $i++) {
    if ($raw[$i] -eq 0x41 -and $raw[$i+1] -eq 0x56 -and $raw[$i+2] -eq 0x42 -and $raw[$i+3] -eq 0x30) {
        $avbOff = $i
        break
    }
}
if ($avbOff -lt 0) { throw "Rodapé AVB0 não encontrado" }
$sp = [BitConverter]::ToUInt32($raw, 0)
$reset = [BitConverter]::ToUInt32($raw, 4)
if ($sp -lt 0x100 -or $sp -gt 0x10000 -or ($reset -band 1) -eq 0 -or $reset -ge $avbOff) {
    throw ("Tabela de vetores inválida: sp=0x{0:X} reset=0x{1:X}" -f $sp, $reset)
}
$fw = New-Object byte[] $avbOff
[Array]::Copy($raw, 0, $fw, 0, $avbOff)
[System.IO.File]::WriteAllBytes("$PWD\firmwares-ai35g\pm_sys", $fw)
"pm_sys extraído: $avbOff bytes (sp=0x{0:X}, reset=0x{1:X})" -f $sp, $reset
```

Para recolocar `wcnmodem.bin`, `gpsgl.bin` e `gpsbd.bin` com o AsteroidOS já ligado:

```powershell
adb push .\firmwares-ai35g\wcnmodem.bin /tmp/wcnmodem.bin
adb push .\firmwares-ai35g\gpsgl.bin    /tmp/gpsgl.bin
adb push .\firmwares-ai35g\gpsbd.bin    /tmp/gpsbd.bin
adb shell 'mkdir -p /lib/firmware && cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /lib/firmware/ && chmod 0644 /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && chown root:root /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin && sync'
adb shell 'systemctl restart ai35g-wcn-init.service'
```

Se quiser rodar pelo TWRP antes do primeiro boot, monte o `asteroidos.ext4` e copie para `/tmp/ast/lib/firmware/`:

```powershell
adb push .\firmwares-ai35g\wcnmodem.bin /tmp/wcnmodem.bin
adb push .\firmwares-ai35g\gpsgl.bin    /tmp/gpsgl.bin
adb push .\firmwares-ai35g\gpsbd.bin    /tmp/gpsbd.bin
adb shell 'mknod /dev/block/loop0 b 7 0 2>/dev/null || true; losetup /dev/block/loop0 /sdcard/media/0/asteroidos.ext4; mkdir -p /tmp/ast; mount -o rw /dev/block/loop0 /tmp/ast; mkdir -p /tmp/ast/lib/firmware; cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /tmp/ast/lib/firmware/; chmod 0644 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin; chown 0:0 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin; rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin; sync; umount /tmp/ast; losetup -d /dev/block/loop0 2>/dev/null || true'
```

O `pm_sys` não vai em `/lib/firmware/` nem dentro de `asteroidos.ext4`. Nunca grave o arquivo `pm_sys` cortado de volta em `mmcblk0p31` (sem o rodapé `AVB0`, pode impedir o boot); para restaurar a partição, use sempre o `pm_sys.img` inteiro de 1 MiB.

## Voltar para o Android

Entre no TWRP e restaure o backup do `boot`:

```powershell
adb push .\boot-android-backup.img /tmp/boot-android-backup.img
adb shell 'dd if=/tmp/boot-android-backup.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'rm -f /sdcard/media/0/asteroidos.ext4 /sdcard/adb_ok /tmp/boot-android-backup.img && sync'
adb reboot
```
