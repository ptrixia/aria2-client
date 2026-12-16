# Rust Aria2c Client

Um gerenciador de downloads moderno, leve e personalizável desenvolvido em **Rust** (`eframe`/`egui`), utilizando o motor **aria2c** via JSON-RPC 2.0 — com interface inspirada em clientes de torrent clássicos.

## ✨ Funcionalidades

- **Motor `aria2c` embutido:** O executável standalone já inclui o `aria2c.exe` — basta baixar e usar, sem precisar instalar dependências externas.
- **Suporte completo:** Downloads HTTP, HTTPS, FTP, Magnet Links e arquivos `.torrent`.
- **Interface estilo Torrent:**
  - Barra lateral com filtros por categoria (*Todos, Baixando, Na Fila, Concluídos, Pausados, Com Erro*).
  - Tabela com barra de progresso, velocidade ↓ / ↑, tempo restante (ETA) e status em tempo real.
  - Painel de detalhes inferior com abas (*Geral*, *Arquivos*, *Trackers / Peers*).
- **Personalização completa:**
  - 5 temas prontos (*Escuro, Claro, Midnight Blue, Dracula, Nord*).
  - Seletor de cor de destaque (*Accent Color*).
  - Ajuste de escala da interface, modo de linhas compactas e visibilidade dos painéis.
  - Configurações avançadas de rede (downloads simultâneos, conexões por servidor, limites globais de banda ↓/↑).

## 📥 Download

Baixe a versão mais recente diretamente na aba **[Releases](https://github.com/ptrixia/aria2-client/releases)** e execute o `aria2-client.exe`.

## 🛠️ Compilando do código-fonte

### Pré-requisitos
- [Rust](https://www.rust-lang.org/tools/install) (edition 2021+)
- Windows (para embutir o `bin/aria2c.exe` e o ícone via `winres`)

```powershell
git clone https://github.com/ptrixia/aria2-client.git
cd aria2-client
cargo build --release
```

O executável será gerado em `target/release/aria2-client.exe`.

## 📄 Licença

Este projeto é distribuído sob a licença MIT.
