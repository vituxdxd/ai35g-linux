Português (BR) | [English](en/UPDATE-CHANNEL.md)

# Canal de atualizações

O canal oficial usa as Releases do repositório `vituxdxd/ai35g-linux` para guardar as imagens e um ponteiro assinado no próprio repositório (`updates/<canal>/manifest.json` e `manifest.json.sig`). O cliente no relógio lê esse ponteiro, confere a assinatura e baixa os artefatos da release indicada, direto do app **Atualizações**, sem computador nem TWRP no uso normal.

Cada release publica as imagens e os arquivos de apoio; o ponteiro do canal fica versionado em `updates/stable/` (ou no canal correspondente):

- `asteroid-boot.img.zst` (kernel Linux 7.4, initramfs e DTB no formato SPRD)
- `asteroidos.ext4.zst` (rootfs AsteroidOS com os daemons e apps `ai35g`)
- `manifest.json` (versão, canal, notas e URL/SHA-256 de cada artefato, copiado também para `updates/<canal>/`)
- `manifest.json.sig` (assinatura Ed25519 do manifesto, copiada para `updates/<canal>/`)
- `SHA256SUMS`

Os firmwares proprietários (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin` e `pm_sys`) nunca entram na release. O `ai35g-extract-fw.sh` copia rádio e GNSS das partições do próprio relógio no primeiro boot, e o `ai35g-pmsys-load.py` carrega o `pm_sys` local (`mmcblk0p31`).

## O que roda no relógio

- `ai35g-updaterd`: daemon em Rust (root) que fala com o servidor, valida assinatura e hashes, baixa, descompacta e instala. Escuta em `/run/ai35g-updater.sock` (`root:wheel`, `0660`).
- `ai35g-updates`: interface em Rust (`eframe`/`egui`, 412x502) que abre como app **Atualizações** no menu. Mostra versão instalada, canal, notas, tamanho do download, progresso e o aviso de espaço.
- `ai35g-updater`: CLI para diagnóstico e uso por ADB (`status`, `check`, `install`, `cleanup`, `reboot` e `verify`).
- `ai35g-localed`: daemon Rust que grava o idioma escolhido em `/etc/locale.conf` e em `/home/.system/var/lib/environment/1000/locale.conf`, mantendo a tradução depois de reiniciar.
- `ai35g-boot-ok.service`: confirma o boot novo depois que o sistema chega ao `multi-user.target` e o compositor Wayland (`asteroid-launcher`) permanece ativo, cria `/mnt/sdcard/adb_ok` e remove a flag de teste. Se o boot travar antes disso, o watchdog de 120 s do initramfs grava `boot-recovery` na partição `misc` e reinicia para o TWRP.
- `ai35g-migrate-user-data.service`: roda no início do primeiro boot da imagem nova, monta `asteroidos-prev.ext4` em somente leitura e traz para o sistema atualizado os dados do usuário (`/home/ceres`, redes Wi-Fi, Bluetooth, idioma, fuso, chaves/configurações SSH, senhas, estado do Muse e canal do atualizador) sem alterar o backup de rollback.

## Verificação de segurança

1. O daemon baixa `manifest.json` e `manifest.json.sig` da URL base configurada.
2. Confere a assinatura Ed25519 com a chave pública em `/etc/ai35g-updater/release.pub` (hex da chave pública crua de 32 bytes). A mensagem assinada é `ai35g-release-manifest-v1\n` seguida dos bytes exatos do `manifest.json`.
3. Só depois de validar a assinatura lê o JSON. O manifesto precisa ter `device = ai35g`, o mesmo `channel` configurado, versão válida, um artefato por tipo e URLs HTTPS (ou HTTP apenas se `allow_insecure_http` estiver ligado em configuração de teste).
4. Baixa os artefatos apenas para `/mnt/sdcard/media/0/.ai35g-updater/downloads/` e confere tamanho e SHA-256 do arquivo compactado.
5. Descompacta com a `libzstd` do sistema. Quando o manifesto traz `raw_size_bytes` e `raw_sha256`, confere também a imagem descompactada. A imagem rootfs ainda precisa ter o magic ext4 válido.
6. A imagem nova do rootfs é criada como arquivo esparso (`asteroidos-new.ext4`), o que ocupa só os blocos realmente usados.

A chave privada de assinatura fica fora do repositório, guardada na máquina do mantenedor/EPYC em `/root/ai35g-signing/release-ed25519.key`. A chave pública correspondente é `45eb0206861e8783f13871b2a4927b3cee5b6208f83a00b7b350ae7a1b4d4bfb`, também em `yocto/meta-ai35g/recipes-core/ai35g-daemons/files/release.pub`.

## Instalação e rollback

1. O daemon confere o espaço livre e a bateria antes do download. Antes de instalar, verifica de novo se há pelo menos 15% de carga ou se o relógio está carregando.
2. O app pede dois toques para liberar espaço. O comando `ai35g-updater cleanup` executa a limpeza direto. Os dois removem os backups antigos conhecidos e os downloads do atualizador. Enquanto há uma instalação pendente, o daemon bloqueia a limpeza e novas instalações.
3. O daemon guarda o estado da instalação em `pending.json` e arma o watchdog antes de trocar as imagens. Para o rootfs, cria um link para a imagem atual em `asteroidos-prev.ext4` e substitui `asteroidos.ext4` de uma vez.
4. Para atualizar o boot, salva uma cópia da partição em `ai35g-boot-prev.img`. Se a partição já tiver o mesmo SHA-256 da imagem nova, pula a gravação; caso contrário, grava `/dev/mmcblk0p32` e confere o SHA-256 da leitura. Se a gravação falhar, tenta restaurar a cópia. Uma queda de energia durante a gravação pode exigir recuperação pelo TWRP.
5. No próximo boot, o initramfs encontra `/mnt/sdcard/.ai35g-test-boot` e inicia o watchdog de 120 segundos. No começo da inicialização, `ai35g-migrate-user-data` copia os dados do usuário a partir de `asteroidos-prev.ext4` montado em somente leitura. Depois que o `multi-user.target` e o compositor Wayland estabilizam, o serviço `ai35g-boot-ok` confere a imagem instalada, registra a versão, cria `/mnt/sdcard/adb_ok` e remove a flag de teste.
6. Se o watchdog expirar, o relógio reinicia no TWRP. Restaure os componentes que foram trocados. Para o rootfs, devolva `asteroidos-prev.ext4` a `asteroidos.ext4`. Para o boot, grave `ai35g-boot-prev.img` em `boot`. Depois de conferir a restauração, retire `pending.json` e a flag de teste antes de reiniciar.

O diretório `/mnt/sdcard/media/0/.ai35g-updater/` guarda o estado entre reinicializações. O arquivo `state.json` registra a última versão confirmada. Se ele estiver ausente, o daemon lê `/etc/ai35g-version`.

## Configuração

`/etc/ai35g-updater/config.json`:

```json
{
  "channel": "stable",
  "base_url": "https://raw.githubusercontent.com/vituxdxd/ai35g-linux/main/updates/stable",
  "allow_insecure_http": false,
  "public_key_file": "/etc/ai35g-updater/release.pub"
}
```

Os canais previstos são `stable`, `nightly` e `testing`. O manifesto precisa declarar o mesmo canal configurado. Por padrão o `base_url` aponta para `updates/stable` no branch `main`; para `nightly` ou `testing`, use `updates/nightly` ou `updates/testing`. Em testes locais dá para apontar para um servidor HTTP e ligar `allow_insecure_http`, mas a assinatura continua obrigatória.

## Publicando uma release assinada

O `scripts/make-release-manifest.py` gera o manifesto com `schema: 2`, `kind` (`boot`/`rootfs`), hashes das imagens compactadas e, quando o `zstd` está instalado, também `raw_size_bytes` e `raw_sha256` das imagens descompactadas:

```sh
python3 scripts/make-release-manifest.py \
  --release-dir /caminho/da/release \
  --version v2027.01.10-k7.4-v139 \
  --channel stable \
  --kernel-version "7.4.0-ai35g #16" \
  --notes-file release-notes.md
```

Depois assine e confira:

```sh
python3 scripts/sign-release-manifest.py \
  --manifest /caminho/da/release/manifest.json \
  --key ~/ai35g-signing/release-ed25519.key \
  --pubkey ~/ai35g-signing/release-ed25519.pub

python3 scripts/sign-release-manifest.py \
  --manifest /caminho/da/release/manifest.json \
  --sig /caminho/da/release/manifest.json.sig \
  --pubkey ~/ai35g-signing/release-ed25519.pub --verify
```

O arquivo `manifest.json.sig` tem 64 bytes crus da assinatura Ed25519. A assinatura cobre a mensagem `ai35g-release-manifest-v1\n` mais o conteúdo do `manifest.json`, então qualquer mudança no manifesto invalida a assinatura.

No relógio também dá para conferir um manifesto avulso:

```sh
ai35g-updater verify manifest.json manifest.json.sig /etc/ai35g-updater/release.pub
```

Publicação com `gh`:

```sh
gh release create v2027.01.10-k7.4-v139 \
  asteroid-boot.img.zst asteroidos.ext4.zst \
  manifest.json manifest.json.sig SHA256SUMS \
  --title "AI35G Linux 7.4 (v139)" --notes-file release-notes.md
```

Depois copie o manifesto assinado para o ponteiro do canal e faça commit:

```sh
mkdir -p updates/stable
cp /caminho/da/release/manifest.json updates/stable/manifest.json
cp /caminho/da/release/manifest.json.sig updates/stable/manifest.json.sig
git add updates/stable/manifest.json updates/stable/manifest.json.sig
git commit -m "ai35g: publish signed stable manifest for v139"
git push origin main
```

O ponteiro em `updates/stable/` é o que os relógios consultam; os arquivos da release continuam sendo baixados pelas URLs assinadas dentro do manifesto.

Se a chave for trocada, atualize `release.pub` no repositório e em `/etc/ai35g-updater/release.pub` antes de publicar a release seguinte.
