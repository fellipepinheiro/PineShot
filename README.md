# PineShot

**Capture, anote e compartilhe.** Um produto **Pinheiro Soluções**.

Ferramenta de captura de tela para Windows escrita em Rust, no estilo do ShareX: fica na bandeja do sistema, responde a atalhos globais, abre um editor de anotações e envia as imagens para a nuvem.

## Recursos

| Área | O que faz |
|---|---|
| Captura | Região (com detecção de janela e monitor sob o cursor, lupa e mira), tela inteira (todos os monitores), janela ativa e monitor atual. Atraso opcional e cursor opcional. |
| Anotação ao vivo | Depois de selecionar a região, a barra do editor aparece sobre ela: desenhe (seta, formas, texto, etapas, pixelar, desfocar…) e confirme com **Enter**, ou siga para o editor completo. |
| Gravação de tela | **MP4** (H.264 nativo do Windows via Media Foundation, sem FFmpeg) ou **GIF** animado de uma região, janela ou monitor. Moldura vermelha marca a área gravada e a barra REC (parar/descartar) fica invisível no vídeo. O mesmo atalho para a gravação. |
| Seletor de cor | Lupa com zoom de pixel; copia `#RRGGBB` (tecla **C** durante a seleção de região também funciona). |
| Editor | Seta, retângulo, elipse, linha, caneta, marca-texto, texto, etapas numeradas, pixelar, desfocar e cortar. Desfazer/refazer, zoom (Ctrl+roda), mover (botão do meio/direito), copiar, salvar como. |
| Pós-captura | Abrir no editor → salvar → copiar imagem → enviar → copiar link → notificação (cada etapa configurável). |
| Upload | Imgur (Client ID) ou **uploaders personalizados compatíveis com `.sxcu`** (multipart, binary, form, JSON; modelos `{json:caminho}`, `$json:caminho$`, `{response}`, `{filename}`). Importa e exporta `.sxcu`. |
| Histórico | Miniaturas, filtro, abrir, mostrar na pasta, editar, reenviar, copiar caminho e link, e link de exclusão. |
| Sistema | Ícone na bandeja, instância única, iniciar com o Windows (`--silent`), DPI por monitor. |

### Atalhos padrão

| Ação | Atalho |
|---|---|
| Capturar região | `Ctrl+PrintScreen` |
| Tela inteira | `PrintScreen` |
| Janela ativa | `Alt+PrintScreen` |
| Monitor atual | `Shift+PrintScreen` |
| Gravar vídeo (MP4) — iniciar/parar | `Ctrl+Shift+PrintScreen` |
| Gravar GIF — iniciar/parar | `Ctrl+Alt+PrintScreen` |

No Windows 11, desative *Configurações › Acessibilidade › Teclado › "Usar a tecla Print Screen para abrir a captura de tela"* para liberar a tecla PrintScreen.

## Compilar

Pré-requisitos: [Rust](https://rustup.rs) e o Visual Studio Build Tools (C++).

```powershell
# Recomendado: build fora do OneDrive, para não sincronizar GBs de arquivos intermediários
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PineShot-build"
cargo build --release
# Executável: $env:LOCALAPPDATA\PineShot-build\release\PineShot.exe
```

`cargo test` roda os testes do motor de modelos de upload.

## Instalar nas máquinas

O `PineShot.exe` é um executável nativo e autônomo: não precisa do Rust nem do Visual C++ Redistributable (o runtime C é embutido via `.cargo/config.toml`). Funciona no Windows 10 e 11 (64 bits).

O PineShot é instalado em `C:\Program Files\PineShot`, com atalho no menu Iniciar e entrada em "Aplicativos instalados" (para desinstalar). Configurações e histórico ficam em `%APPDATA%\PineShot`, por usuário.

**MSI (recomendado para distribuir).** `dist\PineShot-0.1.0-x64.msi`: duplo clique, ou instalação silenciosa/em massa (GPO, Intune):

```powershell
msiexec /i PineShot-0.1.0-x64.msi /qn
```

Para gerar o MSI (usa o WiX 5; `cargo build --release` incluso):

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-msi.ps1
```

**Script PowerShell (sem ferramentas extras).** Copie `installer\install.ps1` e o `PineShot.exe` para a mesma pasta e rode:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Opções: `-Exe caminho\PineShot.exe`, `-NoStartup` (não iniciar com o Windows), `-Uninstall`.

**Instalador `.exe` (Inno Setup 6).** Gera `dist\PineShot-Setup-0.1.0.exe`, que também instala em `C:\Program Files\PineShot` e aceita instalação silenciosa (`/VERYSILENT`):

```powershell
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" installer\PineShot.iss
```

## Linux (Fedora e outras distribuições) — AppImage

`dist/PineShot-0.1.0-x86_64.AppImage` roda em qualquer distribuição x86_64 com glibc 2.28 ou mais nova (Fedora 29+, Ubuntu 20.04+, Debian 10+), sem instalar dependências:

```bash
chmod +x PineShot-0.1.0-x86_64.AppImage
./PineShot-0.1.0-x86_64.AppImage
```

Para integrá-lo ao menu de aplicativos, use o [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) (Flathub) ou copie para `~/Applications`.

**Atalhos de teclado.** O Wayland não deixa aplicativos registrarem atalhos globais. Crie-os em *Configurações › Teclado › Atalhos de teclado › Atalhos personalizados*, apontando para o AppImage com um destes argumentos (uma instância já aberta recebe o pedido):

| Argumento | Ação |
|---|---|
| `--region` | Capturar região (com anotação ao vivo) |
| `--fullscreen` | Capturar tela inteira |
| `--window` | Janela ativa (no Wayland, tela inteira) |
| `--color` | Seletor de cor |
| `--record-gif` / `--record-video` | Gravar (somente em sessões X11) |
| `--open` / `--folder` | Abrir o PineShot / a pasta de capturas |

**Diferenças em relação ao Windows:**
- **Captura:** no Wayland (padrão do Fedora), passa pelo portal do sistema. Na primeira vez, o GNOME pede permissão. A seleção não "encaixa" em janelas, porque o Wayland não informa onde elas estão.
- **Gravação de vídeo/GIF:** ainda não funciona no Wayland, só em sessões X11. O MP4 usa o `ffmpeg` instalado no sistema (`sudo dnf install ffmpeg-free`).
- **Bandeja:** não há ícone de bandeja (o GNOME não exibe por padrão). Abrir o PineShot de novo traz a janela principal.

**Compilar o AppImage** (em qualquer Linux ou WSL; sem `sudo` nem pacotes `-dev`: usa rustup + zig + cargo-zigbuild):

```bash
packaging/linux/build-appimage.sh
```

## Estrutura

```
build.rs          gera o .ico a partir do logo e embute os recursos no .exe
src/main.rs       loop principal (bandeja/atalhos) e fluxo de captura
src/app.rs        estado central: configurações, histórico, bandeja, atalhos e uploads
src/capture.rs    captura GDI, monitores e janelas (Win32)
src/capture_linux.rs  captura no Linux: X11 (x11rb) e Wayland (portal XDG via D-Bus)
src/instance.rs   instância única e comandos de linha (--region etc.) por plataforma
src/overlay.rs    seleção de região e de cor em tela cheia
src/editor.rs     editor de anotações (egui)
src/record.rs     gravação MP4 (Media Foundation no Windows, ffmpeg no Linux) / GIF, moldura e barra REC
installer/        MSI (WiX), script PowerShell e Inno Setup
packaging/linux/  AppImage (AppRun, .desktop, scripts de build)
src/render.rs     rasterização final das anotações (tiny-skia + ab_glyph)
src/upload.rs     uploaders .sxcu e Imgur
src/history.rs    histórico (JSON)
src/config.rs     configurações (JSON), nomes de arquivo e salvamento
src/branding.rs   cores, fontes e tema da Pinheiro Soluções
src/logo.rs       logo desenhado em código (ícone do app, da bandeja e das janelas)
```

Os dados ficam em `%APPDATA%\PineShot\` (`settings.json` e `history.json`). As capturas são salvas por padrão em `Imagens\PineShot\AAAA-MM\`.

Para mudar a paleta da marca, edite as constantes em `src/branding.rs` e `src/logo.rs`.

## Ainda não implementado (em relação ao ShareX)

Gravação de áudio, OCR, leitor de QR code, captura com rolagem, fluxos de trabalho múltiplos e encurtadores de URL.

---
© 2026 Pinheiro Soluções
