# Catatan keamanan dan privasi

## Sebelum menjalankan

EXE Windows ini hasil kompilasi silang dari source Agadev Music dan belum ditandatangani. Pengujian berlangsung di Linux. Jika kamu ragu, periksa source dan bangun sendiri. Jangan menonaktifkan antivirus atau mengabaikan peringatan Windows. Opsi --offline memulai aplikasi tanpa permintaan katalog. Tidak ada updater otomatis, telemetry buatan aplikasi, server publik, akses profil atau cookie browser, maupun registrasi startup.

Komponen buatan proyek melarang unsafe Rust. Dependensi, pustaka grafis, driver, dan API sistem memiliki batas keamanan masing-masing. Build pertama lewat Cargo bisa mengunduh dan menjalankan build script dependency. Gunakan Cargo.lock dan tinjau cargo tree --locked. SHA-256 membantu memeriksa kesesuaian file dengan paket yang dibagikan. Angka itu tidak membuktikan bahwa program bebas malware.

## Jaringan

- Saat kolom pencarian aktif dalam mode online, teks yang sedang diketik dan region dapat dikirim setelah jeda 280 milidetik ke `music.youtube.com/youtubei/v1/music/get_search_suggestions`. Jika respons tidak memuat lagu, aplikasi mencoba pencarian katalog publik. Permintaan saran ini tidak menggunakan akun atau cookie login. Menutup panel atau mengubah teks membuat aplikasi mengabaikan respons lama. Permintaan yang sudah terkirim bisa selesai. Mode offline menonaktifkan permintaan tersebut.

- **Explore → Musik Untukmu** mengurutkan lagu di perangkat. Saat tab dibuka atau diperbarui dalam mode online, aplikasi dapat meminta metadata radio ke `music.youtube.com/youtubei/v1/next` menggunakan region dan ID dari maksimal dua lagu YouTube, satu per permintaan. Permintaan radio ini tidak menyertakan cookie login, token, nama file lokal, hitungan putar, atau daftar riwayat. Saat kamu meninggalkan tab, aplikasi mengabaikan hasil yang terlambat. Mode offline menonaktifkan permintaan ini.

- **Smart Autoplay** aktif secara bawaan. Saat lagu YouTube terakhir di antrean diputar online, aplikasi meminta metadata radio melalui HTTPS ke `music.youtube.com/youtubei/v1/next` dengan ID video dan region. Permintaan ini tidak memakai cookie login, token, atau daftar playlist pribadi. Untuk file lokal dan mode offline, rekomendasi dicari di perangkat. Metadata lagu yang dipilih dapat tersimpan di koleksi. Persiapan audio rekomendasi mengikuti mode streaming atau cache yang kamu pilih. Matikan fitur ini di **Smart Queue** atau **Settings** untuk menghentikan rekomendasi berikutnya.

- Pada Windows, video di Now Playing dimuat melalui YouTube IFrame Player di WebView2 menggunakan profil terpisah dari jendela login. YouTube menerima ID video dan permintaan jaringan dari pemutar serta dapat menyimpan data situs di profil tersebut. Untuk item lama yang belum diketahui jenisnya, aplikasi meminta metadata YouTube Music saat Now Playing dibuka secara online. Pemutar video tidak dibuka dalam mode offline.

- Saat masuk Home secara online aplikasi memuat daftar publik dan gambar secara otomatis. Kueri, region dan ID katalog diteruskan melalui HTTPS ke music.youtube.com/youtubei/v1/search atau browse. Streaming langsung aktif secara bawaan dan menyimpan audio di RAM. Dalam mode cache atau saat streaming gagal, aplikasi dapat memakai yt-dlp dan Deno untuk menyimpan audio di folder cache. Aplikasi tidak memberikan cookie atau token kepada yt-dlp. yt-dlp dan Deno dicari di folder aplikasi lalu PATH; pakai hanya salinan tepercaya. setup-youtube.ps1 mengambil rilis terbaru dari GitHub dan memeriksa SHA-256 terhadap berkas checksum rilis yang sama.
- Gambar sampul berasal dari tag file yang dipilih atau dari daftar host Google dan YouTube di src/art.rs. Aplikasi membatasi ukuran respons dan dimensi gambar serta menolak pengalihan otomatis. Permintaan yang sedang berlangsung saat beralih mode bisa selesai sesudahnya.
- **Smart Network Cache** aktif secara bawaan. Sampul katalog publik dan thumbnail standar video dapat disimpan di `network-v1` dalam folder cache aktif. Nama file memakai SHA-256 dari URL. Gambar tidak dienkripsi dan dapat mengungkap konten yang dibuka. Gambar berlaku paling lama 7 hari. File kedaluwarsa dapat tetap ada sampai digunakan kembali, dipangkas, atau dihapus. URL berparameter dan gambar dari daftar playlist akun dilewati oleh cache disk.
- Cache katalog dan pencarian hanya memakai RAM. Permintaan playlist akun, video yang disukai, tautan playlist dan permintaan dengan API key atau token melewati cache ini. **Settings → Smart Network Cache → Hapus cache jaringan** membersihkan cache katalog dan sampul di folder aktif. Riwayat, koleksi tersimpan, audio dan lirik dikelola terpisah.
- Pencarian publik opsional mengirim API key ke www.googleapis.com. Aplikasi menyimpan key ini di memori selama sesi. Jaga kerahasiaan key.
- Di disk, library.json menyimpan path file, judul, riwayat, playlist, favorit, offset lirik dan pengaturan. Jika kamu menautkan lagu, aplikasi juga menyimpan ID katalog beserta nomor entri lokal di library.json. Data lokal ini tidak dienkripsi. File audio dan lirik dibaca sesuai path yang diimpor. Import folder hanya memindai folder pilihan pengguna, bukan seluruh disk atau folder lain secara otomatis; symlink dan junction dilewati. Folder pilihan dan file yang dimasukkan tetap di perangkat. Ikon foto dikompilasi ke EXE; tidak ada unduhan ikon saat program dijalankan. Pakai file media dan konfigurasi yang tepercaya. Aplikasi tidak mengunggah koleksi untuk mencocokkannya.

Jika lagu tidak punya file lirik, judul dan artisnya (termasuk untuk file lokal) dikirim ke lrclib.net, dan ID lagu online ke music.youtube.com. Mode offline mematikan pencarian ini. Hasil untuk lagu online disimpan sebagai .lrc di stream-cache.

Mode streaming langsung mengambil audio lewat HTTPS dari server *.googlevideo.com saja, disimpan di memori.

Sign in with Google membuka halaman Google di proses WebView2 terpisah. Aplikasi tidak membaca password. Cookie sesi (setara akses akun YouTube) dipegang di memori, dikirim hanya ke music.youtube.com, dan disimpan oleh WebView2 di folder data/youtube-login. Jangan bagikan folder itu. Sign out menghapusnya.

Discord Rich Presence aktif secara bawaan pada instalasi baru dan saat memperbarui versi lama tanpa Application ID. Untuk berhenti berbagi, ubah sakelar **Settings → Discord Rich Presence** ke **OFF**. Saat aktif, aplikasi meneruskan teks status, metadata yang dipilih, informasi waktu, gambar dan tautan tombol yang diaktifkan ke Discord desktop. Orang yang dapat melihat aktivitasmu dapat melihat informasi tersebut. Sampul dan tombol YouTube dapat mengungkap ID video meskipun judul disembunyikan. Jangan gunakan tautan yang mengandung token atau informasi pribadi. Format dan URL kustom disimpan di library.json. Untuk file lokal, judul bisa berasal dari nama file jika tag judul kosong. Aplikasi tidak mengunggah file audio, sampul lokal, atau jalur folder ke Discord. Saat berbagi aktif, lagu lokal juga dapat tampil di Discord sesuai pengaturan yang tersimpan.

## Pemeriksaan dependensi

Versi pada Cargo.lock dibandingkan dengan rentang patched dan unaffected di snapshot RustSec dari https://github.com/RustSec/advisory-db. Perbandingan lokal memakai parser TOML dan semver, melewati entri yang sudah ditarik. Snapshot arsip memiliki SHA-256 9fa5ec5b03118a0f144c86d99da946529cbe3aa9ce3b88caf3ca946e5e2ae698.

Setelah pembaruan serde_json ke 1.0.157 dan rand ke 0.9.5, pembandingan tersebut hanya mengembalikan enam penanda unmaintained.

| Paket | Advisory |
|---|---|
| paste 1.0.15 | RUSTSEC-2024-0436 |
| rustls-pemfile 2.2.0 | RUSTSEC-2025-0134 |
| ttf-parser 0.25.1 | RUSTSEC-2026-0192 |
| zbus_names 4.3.5 | RUSTSEC-2026-0371 |
| zvariant 5.15.1 | RUSTSEC-2026-0370 |
| zvariant_derive 5.15.1 | RUSTSEC-2026-0372 |

Tiga paket pertama muncul di pohon dependensi target Windows, termasuk dependency saat build. Tiga sisanya ada di lockfile untuk platform lain. Penanda tersebut menunjukkan status pemeliharaan. Pemeriksaan terbatas pada metadata versi dan tidak menilai seluruh isi dependency, aplikasi Aeri asli atau perilaku EXE di Windows. Tidak dilakukan pemindaian antivirus. Untuk pemeriksaan lebih lanjut, gunakan cargo audit dengan database terbaru dan pemindaian lokal Microsoft Defender.
