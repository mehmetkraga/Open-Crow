<p align="center">
  <img src="docs/crow.svg" width="72" alt="Open Crow">
</p>

<h1 align="center">Open Crow</h1>

<p align="center">
  Kendi API anahtarınla çalışan, masaüstü için yerel kodlama ajanı.<br>
  Rust ile sıfırdan yazıldı. Tek dosya, Electron yok, tarayıcı yok.
</p>

<p align="center">
  <a href="https://mehmetkraga.github.io/Open-Crow/">Site</a> ·
  <a href="https://github.com/mehmetkraga/Open-Crow/releases">İndir</a> ·
  <a href="#derleme">Derleme</a> ·
  <a href="#english">English</a>
</p>

<p align="center">
  <img src="docs/screens/approval.png" alt="Open Crow: ajan bir dosyayı düzenledi ve bir komut için onay bekliyor">
</p>

## Ne yapar

Open Crow bir klasörü açar, ne istediğini yazarsın, ajan dosyaları okur, düzenler, komut çalıştırır
ve her adımı bir **iz** (izlek) olarak önüne serer. Hangi modeli kullanacağını sen seçersin:
OpenAI uyumlu her sağlayıcı ya da kendi makinendeki yerel model.

- **Kendi anahtarın.** OpenAI, OpenRouter, Anthropic, Google Gemini, DeepSeek, Groq, Mistral, xAI,
  LM Studio, Ollama ya da herhangi bir özel adres. Anahtarlar Windows Kimlik Bilgisi Yöneticisi'nde
  saklanır, düz metin dosyasına yazılmaz.
- **Görünür iz.** Her mesaj, düşünce ve araç çağrısı tek bir omurga üzerinde sıralanır. Çalışan adım
  yanardöner bir ışıkla akar, onay bekleyen adım sarıya döner.
- **Dört onay modu.** Plan (yalnız okur), Sor (her yazmada sorar), Düzenle (dosya yazar, komut için
  sorar), Serbest. `Shift+Tab` ile değişir. Onay kartında `Y` bir kez, `A` hep, `N` reddet.
- **İzin kuralları.** `run_command(cargo *)` gibi kalıplarla izin ver, sor, engelle listeleri;
  proje başına `.opencrow/settings.json`.
- **Tur tur geri alma.** Ajanın dokunduğu her dosyanın önceki hâli saklanır. Masadaki Değişiklikler
  sekmesinde farkı gör, tek tıkla bütün turu geri al.
- **Masa.** Sağ panelde dosya ağacı, sözdizimi renkli görüntüleyici, Markdown önizleme, değişiklikler,
  ajanın görev listesi ve kendi konsolun.
- **Komut paleti.** `Ctrl+K`: komutlar, izler, dosyalar, modeller, son klasörler; bulanık arama.
- **Araçlar.** `list_dir`, `read_file`, `write_file`, `edit_file`, `delete_file`, `grep`, `glob`,
  `run_command`, `web_fetch`, `web_search`, `todo_write`, `task` (alt ajan) ve MCP sunucularından
  gelen araçlar.
- **Proje belleği.** `OPENCROW.md`, `CLAUDE.md` ya da `AGENTS.md` otomatik okunur. Beceriler
  `.opencrow/skills`, `.claude/skills` ve `.agents/skills` klasörlerinden yüklenir.
- **Bağlam yönetimi.** Yazı alanındaki küçük pasta bağlamın ne kadar dolduğunu gösterir; `/ozet`
  eski turları özetleyip yer açar.

<table>
  <tr>
    <td><img src="docs/screens/welcome.png" alt="Karşılama ekranı"></td>
    <td><img src="docs/screens/changes.png" alt="Değişiklikler sekmesi ve fark görünümü"></td>
  </tr>
  <tr>
    <td><img src="docs/screens/palette.png" alt="Komut paleti"></td>
    <td><img src="docs/screens/settings.png" alt="Sağlayıcı ayarları"></td>
  </tr>
</table>

## Kısayollar

| Tuş | İş |
| --- | --- |
| `Enter` / `Shift+Enter` | Gönder / yeni satır. Ajan çalışırken `Enter` mesajı sıraya alır |
| `Esc` | Yanıtı durdur, açık pencereyi kapat |
| `Shift+Tab` | Onay modunu değiştir |
| `Ctrl+K` | Komut paleti |
| `Ctrl+N` / `Ctrl+O` | Yeni iz / klasör aç |
| `Ctrl+B` / `Ctrl+J` | Sol iz listesi / sağ masa |
| `Ctrl+,` | Ayarlar |
| `/` ve `@` | Komutlar ve dosya ekleme |

Komutlar: `/yeni`, `/model`, `/ozet`, `/geri-al`, `/kopyala`, `/aktar`, `/init`, `/bellek`,
`/beceriler`, `/yardim`.

## Derleme

Rust 1.88 ya da üstü gerekir (2024 sürümü).

```powershell
git clone https://github.com/mehmetkraga/Open-Crow.git
cd Open-Crow
cargo run --release
```

Testler: `cargo test`.

Veriler `%APPDATA%\OpenCrow\OpenCrow\data` altında durur. Taşınabilir kullanım ya da deneme için
`OPENCROW_DATA` ortam değişkeniyle başka bir klasör verebilirsin.

### Kaynak düzeni

```
src/
  agent/      sağlayıcı akışı (SSE), araçlar, izinler, MCP, web, çalışma klasörü
  ui/         iz, yazı alanı, masa, palet, ayarlar, Markdown, sözdizimi renkleri, sürü
  app.rs      durum, eylemler, ajan olayları
  theme.rs    renkler, yazı tipleri, elle çizilen simgeler, karga işareti
```

Arayüz [egui](https://github.com/emilk/egui) ile anında modda çizilir. Ajan bir tokio çalışma
zamanında koşar ve olayları kanaldan arayüze yollar; çizim kodu yalnız eylem üretir, durum değişikliği
kare sonunda tek yerden uygulanır. Bu yüzden düzen kayması ve yarım kalmış durum olmaz.

## Sürüm 3

Open Crow 2.x bir Electron uygulamasıydı. 3.0 aynı fikrin Rust ile sıfırdan yazılmış hâlidir:
yeni tasarım dili, yeni ajan çekirdeği, yeni arayüz. Eski sürüm `v2-electron` etiketinde durur.

## Lisans

MIT. Ayrıntı [LICENSE](LICENSE) dosyasında.

---

## English

**Open Crow** is a local coding agent for the desktop that runs on your own API keys. It is written
from scratch in Rust with egui: a single native binary, no Electron, no browser.

Open a folder, describe what you want, and the agent reads, edits and runs things while every step
shows up on a visible trace. It works with any OpenAI-compatible provider (OpenAI, OpenRouter,
Anthropic, Gemini, DeepSeek, Groq, Mistral, xAI) or a local model through LM Studio or Ollama. Keys
live in the Windows Credential Manager.

Highlights: four approval modes, pattern-based permission rules, per-turn undo with diffs, a side desk
with file tree, viewer, changes, tasks and console, a fuzzy command palette (`Ctrl+K`), MCP tools,
skills, and project memory files (`OPENCROW.md`, `CLAUDE.md`, `AGENTS.md`).

Build with `cargo run --release` (Rust 1.88+). The interface is currently in Turkish.
