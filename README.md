# Agadev Music v0.33.0

[Paket portabel Windows x64](https://github.com/bubusky12/Agadev-Music/releases) tersedia di GitHub Releases.

Di Agadev Music, buka **Settings** dan klik **Periksa update**. Repo privat memerlukan akun GitHub dengan akses baca yang sudah masuk melalui Git Credential Manager.

## Home Customization

Buka **Settings → Home Customization** atau klik ikon pengaturan di sebelah kanan **Home** saat sidebar terbuka.

- Di **Bagian Home**, centang bagian yang ingin ditampilkan. Seret pegangan di kiri atau klik panah naik dan turun untuk mengubah urutan. Susunan ini berlaku di Default, Liquid Glass V1, dan Liquid Glass V2.
- **Favorites** dan **Recently Discovered** bisa ditambahkan ke Home. Masing-masing menampilkan hingga 12 lagu yang tersedia. Keduanya tersembunyi secara bawaan agar susunan lama tetap sama.
- **Local library** biasanya muncul saat offline atau ketika rekomendasi gagal dimuat. Centang **Tampilkan Local library juga saat online** untuk selalu melihat koleksi di Home.
- Di **Kategori YouTube**, atur urutan dan tampilan kategori yang pernah dimuat di Home. Buka Home saat online terlebih dahulu jika daftar masih kosong. Agadev mencocokkan kategori berdasarkan judul. Judul baru muncul di akhir daftar setelah kamu menyesuaikan kategori. Menonaktifkan bagian **YouTube Music** menghentikan permintaan baru untuk rekomendasi Home.

Klik **Simpan** untuk menerapkan perubahan atau **Batal** untuk membuangnya. **Reset** lalu **Simpan** mengembalikan susunan kedua tab ke bawaan. Jika semua bagian disembunyikan, tombol **Atur Home** tetap tersedia di halaman Home.

Pengaturan disimpan di perangkat. Mengubah susunan tidak menghapus lagu, riwayat, atau playlist dan tidak mengubah antrean yang sedang diputar. Saat memulai antrean baru dari kategori YouTube di Home, kategori yang disembunyikan dilewati.

## Accent Editor di Liquid Glass V2

Pilih **Settings → Tampilan aplikasi → Liquid Glass V2**. **Accent Editor** muncul di bawah **Animated Transitions**. Pilih salah satu dari enam warna atau klik kotak warna di sampingnya untuk membuat aksen kustom. Kode warna tampil di sebelah pemilih warna.

Atur **Transparansi kaca** dari 0 hingga 90% dan **Ketebalan tepi** dari 0 hingga 3 pt. Lihat perubahan langsung pada sidebar, bilah pencarian, antrean, dan pemutar. **Reset aksen & kaca** mengembalikan aksen mint, transparansi 32%, dan tepi 1 pt tanpa mengganti gambar latar.

Profil lama mempertahankan nilai transparansi sebelumnya. Perubahan transparansi V1 dan V2 tersimpan terpisah. Keduanya tetap berbagi latar Liquid Glass.

## Screenshot Liquid Glass V2

Pilih **Settings > Tampilan aplikasi > Liquid Glass V2** untuk memakai tema ini.

**Now Playing** dengan sampul besar, panel lirik, dan kontrol pemutar.

![Now Playing dalam tema Liquid Glass V2](docs/screenshots/liquid-glass-v2-now-playing.png)

<details>
<summary>Lihat Listening Statistics dan Playlist Folder</summary>

**Listening Statistics** menampilkan waktu dengar, grafik harian, serta lagu dan artis teratas.

![Listening Statistics dalam tema Liquid Glass V2](docs/screenshots/liquid-glass-v2-statistics.png)

**Playlist Folder** mengelompokkan playlist lokal dan YouTube.

![Playlist Folder dalam tema Liquid Glass V2](docs/screenshots/liquid-glass-v2-playlist-folders.png)

</details>

Gambar berasal dari pratinjau UI aplikasi. Nama lagu, sampul, lirik, playlist, dan angka statistik memakai data contoh.

## Riwayat pencarian

Klik kolom pencarian yang kosong untuk melihat 20 pencarian terakhir di perangkat ini. Klik salah satu kata kunci atau pilih dengan panah atas/bawah dan Enter untuk mencari lagi. Ketik untuk membuka saran seperti biasa. Gunakan tombol × pada baris untuk menghapus satu entri atau **Hapus semua** untuk mengosongkan daftar. Tombol × di kolom pencarian mengosongkan teks.

Aplikasi menyimpan kata kunci yang dikirim lewat Enter, tombol cari, atau pilihan frasa. Membuka daftar riwayat bekerja secara lokal. Riwayat putar tersimpan terpisah.

## Audio dan Video di Now Playing

Video YouTube mulai dalam mode **Audio**, memakai sampul dan pemutar audio. Di Now Playing, pilih **Video** di atas area media untuk menonton. Pilih **Audio** untuk kembali ke sampul. Pergantian mengikuti posisi dan status jeda lagu. Setiap lagu baru kembali ke mode Audio.

Pilihan ini tersedia untuk item yang teridentifikasi sebagai video YouTube. Lagu audio YouTube Music dan file lokal tetap memakai sampul. Cinema Mode tersedia setelah pemutar video aktif. Jika video gagal dimuat, aplikasi kembali ke audio.

## Monitor RAM

Sejak v0.27.1, angka RAM utama pada Performance Monitor memakai **private working set** proses Agadev Music, seperti kolom Memory di Task Manager. Nilai ditampilkan dengan satu angka desimal. Satuan MB mengikuti tampilan Windows dengan 1.048.576 byte per MB.

Arahkan kursor ke monitor di header atau ke angka monitor di Settings untuk melihat **total working set**, termasuk memori bersama. Pengambilan sampel dilakukan sekitar sekali per detik, sehingga nilainya dapat sedikit berbeda dari Task Manager pada saat tertentu. Proses pendamping seperti WebView2 dihitung terpisah. Jika Windows belum mendukung penghitung private working set, angka RAM utama menampilkan tanda -- dan total working set tetap tersedia apabila dapat dibaca.

## Tampilan aplikasi

Di bagian atas **Settings**, pilih **Default** atau **Liquid Glass**. Pilihan langsung berlaku dan tersimpan di perangkat. Instalasi baru dan pengguna versi lama tetap memakai **Default** sampai mengubahnya sendiri.

**Liquid Glass** memakai latar gelap, daftar lagu tanpa kartu, dan aksen mint. Indikator lagu aktif bergerak di sebelah durasi selama pemutaran. Permukaan transparan di bilah pemutar mengikuti warna sampul, dengan garis progres selebar jendela di atas kontrol. Klik baris untuk memutar lagu, ikon hati untuk menyukai lagu, atau tombol tiga titik untuk membuka opsi lainnya. Klik kanan tetap tersedia. Tekan **+** di samping **Playlists** untuk menampilkan kolom nama playlist.

Pilih **Default** untuk memakai kembali warna, mode terang, wallpaper dan animasi latar yang sebelumnya disimpan. Dynamic Island dan Mini Player tetap memakai pengaturan masing-masing.

## Optimasi lirik dan Dynamic Island

Ketiga optimasi ini bekerja otomatis.

- **Smart Lyrics Cache** memakai ulang teks yang sudah dibersihkan dari penanda waktu per kata. Pemutar mengingat tata letak baris yang terlihat di Now Playing dan satu baris aktif di Dynamic Island. Saat teks berubah, tampilan mengikuti versi terbaru. Koreksi waktu dan offset manual tetap mengikuti posisi putar. Cache tampilan berada di RAM dan tidak menulis ulang file lirik.
- **Idle Worker Cleanup** menghentikan empat pekerja pemuat sampul dan melepas klien HTTP mereka setelah 10 detik tanpa pekerjaan di tampilan utama atau Mini Player. Sampul yang tampil tetap tersedia. Permintaan baru otomatis mengaktifkan pemuat lagi. Dynamic Island dalam mode hemat memori tetap melepas pemuat segera setelah tugas selesai.
- **Dynamic Island Adaptive FPS** menargetkan 20 FPS saat tampilan kecil, 24 FPS saat terbuka, dan 30 FPS ketika kursor berada di atasnya. Animasi perpindahan baris lirik menargetkan 60 FPS. Pemutar juga menjadwalkan pembaruan menjelang baris berikutnya. Saat musik dijeda dan tampilan stabil, animasi rutin berhenti. Perangkat, tampilan, dan aktivitas lain dapat memengaruhi FPS aktual.

## Optimasi sesi, sampul, dan daftar

- **Smart Library Index** mengenali ID video yang sudah ada di library dan memperbarui indeks saat lagu ditambahkan. Pencarian lokal memakai ulang teks judul, artis, dan album selama kamu mengetik. Semua lagu tetap bisa dicari saat batas cache tercapai. Indeks ID video dilepas setelah 60 detik tanpa pemakaian dan dibentuk kembali ketika diperlukan.
- **Smart Memory Cleanup** melepas sampul yang tidak terlihat selama 10 detik dan teks pencarian yang tidak dipakai selama 20 detik. Ketika jendela diminimalkan, sampul dari tampilan terakhir dipertahankan. Halaman katalog berbagi data dengan cache, dan hasil sementara Smart Playlist serta Wrapped dilepas saat tab ditinggalkan. Draf playlist, riwayat, statistik, lirik, dan file audio tetap tersimpan.
- **Lazy Queue Loading** bekerja otomatis saat kamu memutar lagu dari katalog. Seluruh urutan tetap tersedia di Smart Queue, termasuk setelah aplikasi dibuka kembali. Untuk lagu online yang belum ada di library, aplikasi menyimpan data ringkas sampai lagu diputar atau dipilih secara manual. Smart Prefetch tetap bisa menyiapkan audio berikutnya. Entri lama di library, riwayat, dan koreksi lirik tetap tersimpan.
- **Smart Session Save V2** menggabungkan perubahan riwayat, posisi antrean, dan pengaturan dalam satu pembaruan tampilan menjadi satu penulisan `library.json`. Aplikasi menulis JSON ringkas ke file sementara dengan buffer 64 KiB, lalu mengganti file lama setelah penulisan berhasil. File dari versi lama tetap bisa dibaca. Saat lagu dijeda atau posisi berubah sekitar lima detik, aplikasi menyimpan progres dan statistik Wrapped ke `progress.json` di latar belakang jika tidak ada penyimpanan penuh. Saat aplikasi ditutup, sesi terakhir disimpan ke `library.json`. Jika aplikasi berhenti mendadak, hanya progres yang cocok dengan versi library dan lagu aktif yang dipulihkan. Tutup aplikasi sebelum menyalin data atau berpindah versi.
- **Adaptive Image Decoder** membaca JPEG besar yang mendukung pengecilan saat decode sesuai kebutuhan tampilan. Saat gambar membutuhkan resolusi penuh, aplikasi memakai jalur normal. Pemrosesan sampul besar dilakukan bergantian supaya penggunaan memori sementara lebih terkendali.
- **Virtual Scrolling V2** menggambar baris dan kartu yang masuk layar pada katalog, hasil pencarian, dan playlist YouTube. Library menggunakan kembali hasil filter dan pengelompokan album atau artis. Urutan antrean tetap mencakup daftar lengkap.

## Mini Player dan Animated Background

- Buka **Settings → Mini Player** untuk memilih ukuran Kecil, Standar, atau Lebar. Pratinjau mengikuti pilihan sampul, nama artis, volume, dan warna aksen. Centang **Selalu di atas** agar jendela mini tetap terlihat saat memakai aplikasi lain. Klik **Buka Mini Player** atau gunakan **Ctrl+M**. Tombol Restore mengembalikan jendela utama.
- **Settings → Tema & latar → Animated Background** mati secara bawaan. Aktifkan untuk menambahkan gradasi bergerak di atas tema bawaan, warna, atau wallpaper. Sesuaikan kecepatan dan intensitas. Animasi mengikuti cakupan tema dan berhenti saat aplikasi kehilangan fokus, diminimalkan, atau memakai Mini Player maupun Dynamic Island.

## Recently Discovered

Buka **Explore → Recently Discovered** untuk menemukan kembali lagu yang pertama kali tercatat kamu dengar dalam 30 hari terakhir. Lagu dengan tanggal pertama dengar paling baru muncul di atas. Memutar ulang lagu lama tidak mengubah tanggalnya.

Agadev memakai statistik mendengarkan di perangkat ini. Pemutaran dihitung setelah 30 detik, atau separuh durasi untuk lagu di bawah satu menit. Riwayat yang hanya memiliki jumlah putar tahunan tanpa tanggal tidak dianggap sebagai penemuan baru. Klik **Putar semua** untuk mulai mendengarkan atau **Simpan playlist** untuk menyimpan daftar sebelum lagu keluar dari rentang 30 hari.

## Artist Mix

Buka **Explore → Artist Mix**, cari dan pilih 1–5 artis dari koleksi, lalu klik **Buat mix**. Agadev menyusun hingga 30 lagu dari file lokal dan lagu YouTube yang sudah ada di Library. Nama kolaborasi muncul sebagai satu pilihan sesuai kredit artis. Lagu dipilih bergantian selama masing-masing artis masih punya lagu yang tersedia.

Klik **Acak ulang** untuk mengganti urutan atau **Ubah artis** untuk mengedit pilihan. Antrean aktif tetap berjalan sampai kamu menekan **Putar mix** atau memutar salah satu lagu. **Simpan playlist** menyimpan salinan urutan yang terlihat di layar. Kamu bisa membuka kembali mix selama sesi ini.

Kedua tab menyusun daftar di perangkat. Saat offline, hanya lagu dengan file lokal atau cache audio yang tersedia yang bisa dimasukkan.

## Musik Untukmu

Buka **Explore → Musik Untukmu**, di sebelah **Charts**. Aplikasi mengurutkan hingga 12 lagu berdasarkan jumlah putar di Aga Dev Wrapped dari semua tahun. Riwayat terbaru dan favorit membantu jika jumlah putarnya sama atau statistik masih sedikit. Bagian berikutnya menampilkan hingga 12 lagu lain dari artis yang sama di koleksimu.

Saat online, bagian **Mirip dengan …** memakai hingga dua lagu YouTube dari daftar pertama sebagai acuan. Aplikasi mengutamakan dua artis berbeda dan menampilkan hingga 12 saran per lagu. Jika radio tidak tersedia, kamu tetap bisa memakai daftar dari koleksi. Mode offline hanya menampilkan file lokal dan lagu yang tersedia di cache audio.

Klik kartu untuk memutar atau klik kanan untuk memilih **Play Next** dan **Add to queue**. Membuka tab tidak mengubah antrean. Buka kembali tab atau gunakan tombol **Refresh** di sebelah pencarian untuk memperbarui rekomendasi.

### Daily Mix

Di bagian atas **Explore → Musik Untukmu**, klik **Putar mix** untuk mendengarkan pilihan hari ini sesuai urutan. Klik **Lihat daftar** untuk memilih lagu, memakai menu klik kanan, atau memilih **Simpan playlist** agar salinannya tetap ada di Playlists setelah hari berganti.

Daily Mix menyusun hingga 20 lagu dari jumlah putar, riwayat, favorit, dan lagu lain dari artis yang kamu suka. Putar atau sukai lagu terlebih dahulu jika koleksimu masih kosong. Daftar bisa lebih pendek jika lagu yang cocok masih sedikit. Penyusunan dilakukan di perangkat tanpa permintaan jaringan tambahan.

Aplikasi menyimpan tanggal dan urutan lagu hari ini di `library.json`. **Refresh** dan membuka ulang aplikasi mempertahankan urutannya. Saat tanggal lokal berubah, Daily Mix diperbarui di tab yang terbuka atau saat kamu membukanya lagi. Antrean yang sedang diputar tetap berjalan. Mode offline punya daftar tersendiri dari file lokal dan lagu yang tersedia di cache audio.

## Smart Playlists

Klik **Smart** di samping Playlists atau buka **Library → Smart Playlists**. Pilih contoh aturan atau buat sendiri dengan filter sumber, favorit, artis, judul, dan album. Tentukan urutan dan batas 1–200 lagu. Periksa pratinjau lalu klik **Simpan**. Aturan dapat diubah dan dihapus tanpa menghapus lagu.

Isi playlist diperbarui mengikuti koleksi. **Putar lagi** mengikuti History yang berisi paling banyak 100 lagu berbeda. **Paling sering diputar** menggunakan hitungan dari Aga Dev Wrapped, termasuk lagu yang sudah keluar dari History. Antrean yang sedang diputar mempertahankan urutannya.

## Aga Dev Wrapped

Buka **Library → Aga Dev Wrapped** atau klik tombol di **History**. Pilih tahun atau **Semua tahun** untuk melihat waktu dengar, grafik bulanan, serta lima lagu dan artis teratas. Arahkan kursor ke grafik untuk melihat waktu per bulan. Klik **Putar daftar** untuk memutar lagu teratas.

Statistik mulai dihitung sejak memakai versi ini dan disimpan di perangkat bersama Library. Riwayat lama tidak memiliki durasi atau hitungan putar. Pemutar mengukur kemajuan audio dan video dalam detik, mengabaikan jeda dan lompatan posisi. Satu pemutaran dihitung setelah 30 detik atau setengah durasi untuk lagu di bawah satu menit. Peringkat mengikuti jumlah pemutaran, lalu waktu dengar saat jumlahnya sama.

## Romanized Lyrics

Di **Settings → Romanized Lyrics** atau di panel lirik, pilih **Asli**, **Latin**, atau **Asli + Latin**. Mode bawaan adalah Asli. Dynamic Island menampilkan satu baris Latin bila aktif. Waktu, offset, dan teks di file lirik asli tetap sama. Klik baris asli atau cara bacanya untuk menuju posisi yang sama.

Cara baca Korea, Jepang, dan Mandarin diproses secara lokal. Kamus Jepang sudah disertakan dan diekstrak ke cache saat pertama dibutuhkan. Mode Otomatis memakai bacaan Jepang jika lirik mengandung kana, serta pinyin untuk karakter Han lainnya dalam lagu tanpa kana. Pilih bahasa secara manual bila perlu. Nama, lagu campuran, dan karakter dengan banyak bacaan bisa terbaca kurang tepat. Teks tanpa cara baca tetap ditampilkan apa adanya.

## Pencarian langsung

Ketik di kolom pencarian atau tekan **Ctrl+K** untuk memindahkan fokus ke sana. Kecocokan dari koleksi muncul saat kamu mengetik. Setelah jeda singkat, aplikasi menampilkan saran kata kunci dan lagu atau video dari YouTube Music. Dalam mode offline pencarian memakai koleksi di perangkat.

- Klik saran teks atau tekan **Enter** untuk membuka hasil lengkap. Tautan YouTube tetap dibuka lewat Enter atau ikon pencarian.
- Klik judul atau sampul untuk memutar lagu. Klik kanan untuk **Play Next**, **Add to queue**, dan opsi lagu lainnya. Pilihan manual tetap didahulukan.
- Gunakan **↑** dan **↓** untuk memilih baris lalu tekan **Enter**. Tekan **Esc** atau klik di luar panel untuk menutupnya. Tombol **×** mengosongkan kolom pencarian.

## Smart Queue

Klik kanan sampul atau judul lagu di Home, hasil pencarian, Library, atau playlist. **Play Next** menaruh lagu tepat setelah lagu aktif. **Add to queue** menambahkannya setelah pilihan manual lainnya. Keduanya membuka panel **Smart Queue** tanpa memulai atau menghentikan pemutaran. Jika belum ada lagu aktif, tekan Play untuk memulai dari pilihan pertama.

Panel menampilkan **Now Playing**, **Next in Queue** untuk pilihan manual, dan **From this list** untuk sisa daftar yang sedang diputar. Buka **Played earlier** untuk melihat bagian sebelumnya. Jika kamu menambahkan lagu dari **From this list** ke antrean manual, aplikasi memindahkan satu kemunculannya agar tidak muncul dua kali. Kamu tetap bisa menambahkan lagu yang sama lagi secara manual.

Pilihan manual yang belum diputar tetap ada saat kamu memilih lagu atau playlist lain, mengaktifkan shuffle, atau membuka kembali aplikasi. Memutar salah satu pilihan itu akan mengeluarkannya dari bagian berikutnya. **Repeat One** tetap mengulang lagu aktif sampai kamu menekan Next atau mengganti mode pengulangan.

Gunakan panah untuk mengubah urutan dan tanda **×** di baris lagu untuk menghapus satu entri. **Clear queue** meminta konfirmasi sebelum mengosongkan daftar berikutnya. Lagu aktif dan bagian sebelumnya tetap ada.

### Riwayat Antrean

Buka ikon **Queue** di pemutar bawah, pilih **Riwayat Antrean**, lalu klik **Pulihkan**. Agadev menyimpan hingga lima antrean sebelumnya di perangkat saat kamu mengganti daftar atau memakai **Clear queue**. Setiap entri menampilkan lagu terakhir, waktu penyimpanan, posisi pemutaran, dan jumlah lagu. Jika pemutar sedang dijeda, tekan **Play** setelah memulihkan.

Urutan lagu, pilihan **Play Next** dan **Add to queue**, shuffle, serta repeat ikut dipulihkan. Antrean yang kamu tinggalkan masuk ke riwayat sehingga kamu bisa kembali lagi. **Hapus riwayat** hanya membersihkan daftar otomatis. Riwayat dan versi favorit tersimpan di `library.json` dan menggunakan referensi lagu yang sama dengan antrean aktif.

### Simpan Versi Favorit

Di **Smart Queue → Sekarang**, pilih **Simpan Versi Favorit**. Untuk menyimpan antrean lama tanpa memutarnya, pilih **Riwayat Antrean → Simpan**. Beri nama unik hingga 64 karakter, lalu pilih **Simpan favorit**.

Buka **Smart Queue → Favorit → Pulihkan** untuk memakai kembali urutan dan posisi saat disimpan. Mengedit antrean aktif, mengganti playlist atau menghapus riwayat tetap menjaga versi favorit. Untuk menyimpan perubahan, gunakan nama baru. Untuk membuang satu versi, pilih **Hapus → Ya, hapus** di tab **Favorit**. Daftar ini terpisah dari lagu yang kamu sukai di **Favorites**.

Menu klik kanan juga bisa mengubah Favorites, menambahkan lagu ke playlist lokal yang ada atau baru, dan menyalin tautan YouTube Music dengan **Share**. File lokal tidak menampilkan opsi Share.

## Smart Autoplay

Saat lagu terakhir diputar, buka **Smart Queue → Rekomendasi** untuk melihat lagu serupa yang akan diputar berikutnya. Klik judulnya untuk langsung memutar, atau tekan **×** agar pemutaran berhenti setelah lagu ini. **Clear queue** juga membatalkan rekomendasi untuk lagu aktif. Smart Autoplay aktif secara bawaan. Sakelarnya ada di bagian atas **Smart Queue** dan di **Settings**, tepat di bawah Smart Shuffle.

- Untuk lagu YouTube, aplikasi memeriksa rekomendasi radio YouTube Music di latar belakang. Jika ada file lokal yang cocok, pemutar memprioritaskan file tersebut. Saat radio kosong atau gagal, aplikasi mencari alternatif di koleksi.
- Untuk file lokal, aplikasi mencari lagu lain dari artis, album, atau playlist yang sama di perangkat. Dalam mode offline hanya file yang tersedia di perangkat yang bisa dipilih. Jika tidak ada pilihan yang sesuai, pemutaran berhenti.
- Lagu di antrean dan 10 lagu terakhir di History dihindari. **Play Next** dan **Add to queue** selalu didahulukan. Rekomendasi menunggu sampai seluruh daftar selesai dan tidak berjalan selama Repeat One, Repeat All, atau pengulangan A–B aktif.
- Pratinjau rekomendasi tidak masuk antrean tersimpan. Membuka kembali aplikasi tetap menunggu kamu menekan Play.

## Gapless Playback dan Volume Normalization

Buka **Sound → Playback** untuk mengatur kedua fitur. Keduanya aktif secara bawaan dan pilihannya disimpan di perangkat.

- **Gapless Playback** menyiapkan satu lagu berikutnya pada tiga detik terakhir. Pemutar menyambung sampel audio langsung ketika lagu selesai. Atur **Crossfade** ke **0 detik** untuk memakainya. Jika durasi crossfade lebih besar, pemutar memakai crossfade.
- Lagu lokal, cache, dan streaming yang siap diputar bisa tersambung jika jumlah kanal dan laju sampelnya sama. Jika format berbeda, durasi belum diketahui, urutan berikutnya belum pasti atau koneksi belum siap, pergantian biasa tetap berlaku. Jeda yang sudah ada di rekaman atau dihasilkan oleh enkoder bisa tetap terdengar. Saat streaming terputus, pemulihan audio tetap diprioritaskan.
- **Volume Normalization** menyesuaikan penguatan per lagu berdasarkan rata-rata energi audio yang sudah didekode (RMS), dengan sasaran sekitar −18 dBFS. Bagian sangat pelan diabaikan dalam pengukuran. Penguatan dibatasi sekitar +6 dB dan mengikuti ruang yang tersedia sebelum puncak sinyal. Level menyesuaikan secara bertahap dan bisa berubah pada awal lagu. Ini perkiraan selama pemutaran, sehingga hasilnya bisa berbeda dari pengukuran LUFS seluruh lagu.
- Kedua fitur bekerja di pemutar audio bawaan, termasuk saat memakai Dynamic Island. Pemutaran video yang ditangani WebView memakai jalur terpisah. File asli, volume utama, dan pilihan EQ tetap sama.

## Output audio

Buka **Sound → Output audio** atau **Settings → Output audio**. Pilih speaker, headset, atau **Ikuti default Windows**. Pilihan disimpan otomatis dan hanya berlaku di Agadev Music. Saat memakai opsi default, aplikasi memeriksa perubahan output Windows setiap beberapa detik.

Pergantian output meneruskan lagu lokal dan streaming dari posisi saat ini, termasuk saat dijeda atau dalam transisi crossfade. Jika perangkat yang dipilih gagal dibuka, pemutar mempertahankan output yang sedang digunakan. Jika perangkat tersimpan tidak tersedia saat pemutaran dimulai atau terputus di tengah lagu, aplikasi mencoba output default, termasuk speaker. Sambungkan kembali perangkat lalu klik **Segarkan** untuk mencoba pilihan tersimpan lagi.

Video YouTube di Now Playing dan Cinema Mode memakai output WebView2. Setelah video ditutup, lagu kembali memakai output yang dipilih di aplikasi.

## Smart Shuffle

Klik **Smart Shuffle** di Library, Favorites, History, atau playlist lokal untuk mulai memutar dalam urutan acak. Saat lagu sedang diputar, klik ikon acak berbintang di pemutar untuk mengacak sisa antrean. Lagu saat ini dan urutan yang sudah dilewati tetap sama. Klik lagi untuk kembali ke urutan semula selama kamu belum mengedit antrean secara manual.

Smart Shuffle memeriksa hingga 10 lagu terakhir di History dan menyesuaikan jumlahnya untuk daftar pendek. Lagu yang baru diputar mendapat giliran lebih belakangan. Jika ada pilihan, pemutar juga memberi jarak pada lagu dari artis yang sama. Entri dengan judul dan artis yang sama tetap ada dalam antrean. Jika satu lagu mendominasi daftar, beberapa pengulangan bisa terjadi.

**Repeat All** mengacak ulang setiap putaran sambil menghindari lagu terakhir sebagai pembuka. **Repeat One** tetap mengulang lagu pilihanmu. Smart Shuffle hanya menyusun ulang koleksi yang kamu pilih. Untuk memakai acak biasa, hilangkan centang **Settings → Smart Shuffle**.

## Tema dan latar

Buka **Settings → Tema & latar** untuk mengatur warna atau wallpaper. Pilihan disimpan otomatis. Versi ini memakai **Full immersive** sebagai pilihan awal untuk latar kustom, termasuk gambar yang sudah dipilih pada versi sebelumnya.

| Cakupan | Area yang mengikuti latar |
| --- | --- |
| Home only | Hanya area konten Home |
| All pages | Area konten di seluruh halaman, termasuk pencarian, Library, Sound dan Settings |
| Full immersive | Semua area di atas ditambah sidebar, bilah pencarian, antrean dan pemutar bawah |

Halaman lirik tetap mengikuti sampul lagu dalam mode gelap. Mini player dan Dynamic Island mempertahankan tampilannya. Dalam mode **Full immersive**, satu gambar membentang di belakang panel. Kepekatan lapisan panel samping dan antrean sebesar 80%, bilah pencarian 75%, dan pemutar 90%. Kartu lagu mendapat latar semitransparan saat warna atau gambar kustom aktif.

### Pilihan latar

- **Bawaan** mengembalikan gradasi tema terang atau gelap.
- **Warna** menyediakan enam pilihan. Klik kotak di sebelah **Warna kustom** untuk memilih warna lain.
- **Gambar** membuka pemilih file JPG, PNG, atau WebP hingga 32 MB. Atur **Kepekatan lapisan** agar teks mudah dibaca. Gambar dipotong dari tengah sesuai ukuran jendela.

Aplikasi menyimpan satu salinan lokal hingga 1440 × 960 piksel di sebelah `library.json`. Gambar asli boleh dipindah setelah impor. Pilih **Ganti gambar** untuk mengganti salinan atau **Hapus gambar** untuk menghapus salinan dan kembali ke tampilan bawaan. File asli tetap utuh.

**Adaptive Wallpaper** bekerja otomatis pada latar gambar. Ukuran tekstur mengikuti skala layar dan area yang tertutup wallpaper. **Full immersive** memakai ukuran jendela, sedangkan **Home only** dan **All pages** memakai area konten. Saat **Home only** dipilih, halaman Settings cukup memuat ukuran pratinjau.

Saat jendela diubah ukurannya, latar yang sedang tampil tetap terlihat. Setelah ukuran stabil sekitar 240 milidetik, aplikasi menyesuaikan resolusi di latar belakang. Saat kembali dari pratinjau ke Home, gambar yang lebih besar bisa langsung diminta. Setiap penyesuaian membaca salinan lokal sehingga ketajaman tetap terjaga ketika jendela diperbesar lagi. Jika ukuran yang diperlukan sudah mendekati resolusi salinan, aplikasi memakai resolusi penuh.

## Sinkronisasi lirik otomatis

Saat lagu diputar, aplikasi mencocokkan waktu baris dengan perkiraan awal vokal di latar belakang. Baris yang sudah tersimpan langsung tampil selama analisis berjalan. Tampilan Lyrics dan Dynamic Island memakai waktu yang sama. Seluruh baris aktif langsung terang saat waktunya tiba. Teks bergeser halus saat baris berganti. Instrumen yang menonjol atau suara latar bisa memengaruhi perkiraan ini.

Penanda waktu per kata dalam Enhanced LRC tetap tersimpan. Pemutar menyorot baris secara utuh. **Offset** disimpan per lagu. Nilai negatif memajukan lirik yang terlambat dan nilai positif menunda lirik yang terlalu cepat. Saat offset tersimpan berbeda dari nol, aplikasi mempertahankan waktu awal baris dari berkas. Gunakan **Sinkronkan manual** untuk merekam waktu tiap kata.

0.15.0: lagu terakhir, posisinya, antrean, shuffle dan repeat diingat. Saat dibuka lagi, aplikasi tidak memutar sendiri; tekan play untuk melanjutkan.

## Tombol media dan pengaturan pil (0.14.0)

Tombol play/pause, next dan previous di keyboard atau headset kini mengontrol aplikasi, dan judul serta cover tampil di panel volume Windows. Di Settings > Dynamic Island: kecilkan saat tidak disorot, ukuran 80 sampai 140%, dan kepekatan latar.

## Pintasan keyboard

Buka **Settings → Pintasan keyboard**, klik tombol di samping fungsi yang ingin diubah, lalu tekan kombinasi baru. Pengaturan langsung tersimpan. Tekan **Esc** untuk batal. Jika kombinasi sudah dipakai, pilih tombol lain atau ubah pintasan yang bentrok terlebih dahulu. Gunakan **Bawaan** untuk satu fungsi atau **Pulihkan semua** untuk mengembalikan seluruh pintasan. Dua pintasan sinkronisasi lirik harus tetap memiliki tombol.

Pintasan berlaku saat jendela aplikasi atau Dynamic Island aktif dan kamu sedang tidak mengetik. Tombol media Windows dan headset tetap bekerja seperti sebelumnya.

Tekan **←** atau **→** tanpa perlu mengeklik slider volume. Tahan tombol untuk menggeser terus. Persentase volume muncul di atas slider pemutar utama. Jika salah satu tombol panah sudah kamu pakai untuk pintasan lain, pengaturan lama tetap diutamakan.

| Fungsi | Pintasan bawaan |
| --- | --- |
| Putar atau jeda | Space |
| Lagu sebelumnya / berikutnya | Ctrl+← / Ctrl+→ |
| Volume turun / naik 1% | ← / → |
| Volume naik / turun 5% | Ctrl+↑ / Ctrl+↓ |
| Bisukan atau aktifkan suara | Ctrl+Shift+M |
| Mini player | Ctrl+M |
| Buka atau tutup Dynamic Island | Ctrl+I |
| Keluar dari Dynamic Island | Esc |
| Pencarian | Ctrl+K |
| Impor audio | Ctrl+O |
| Muat ulang | F5 |
| Tandai kata / ulangi kata saat sinkronisasi lirik | Enter / Backspace |

## Smart Network Cache

Di **Settings → Smart Network Cache**, kamu bisa mematikan pemakaian ulang data publik, memeriksa ukuran cache, atau memilih **Hapus cache jaringan**. Fitur ini aktif secara bawaan. Gunakan **Refresh** atau **F5** untuk meminta katalog terbaru dan mencoba lagi sampul yang gagal dimuat.

- Aplikasi menggunakan kembali gambar asli yang sudah berhasil dibuka, termasuk setelah aplikasi ditutup dan dibuka lagi. Masa pakainya mengikuti batas dari server hingga 7 hari. Folder `network-v1` di dalam folder cache aktif menampung maksimal 64 MiB atau 1.024 sampul. Aplikasi membuang file lama saat perlu ruang.
- Home, Explore, Charts, dan New releases berlaku 5 menit. Hasil pencarian, halaman artis dan album publik berlaku 2 menit. Cache ini hanya di RAM dengan batas 12 halaman dan anggaran sekitar 512 KiB. Region dan filter pencarian dibedakan.
- Menonaktifkan fitur melepaskan cache katalog dan menghentikan penggunaan cache sampul di disk. **Hapus cache jaringan** membersihkan katalog di RAM dan file sampul pada folder aktif. Gambar yang sedang tampil tetap terlihat. Audio, playlist, lirik, dan pengaturan sinkronisasi tetap ada. Jika ingin membersihkan folder lama, lakukan sebelum mengganti folder cache.

## Smart Cover Cache V2 dan Adaptive Rendering

Kedua optimasi berjalan otomatis. Ukuran thumbnail mengikuti area gambar dan skala DPI layar. Aplikasi memakai gambar yang sudah tersedia sambil menyiapkan versi lebih besar bila diperlukan. Saat kamu berpindah halaman, aplikasi melepas sampul yang tidak terpakai dan membatalkan pekerjaan yang sudah tidak terlihat. Sampul di **Now Playing** tetap menggunakan gambar hingga 640 piksel.

Saat musik diputar, aplikasi menargetkan pembaruan sekitar 10 kali per detik untuk bilah pemutar, 30 kali untuk Dynamic Island dan Now Playing, serta hingga 60 kali saat lirik bergeser. Input pengguna dan hasil unduhan dapat memicu pembaruan lebih awal. Saat jendela diminimalkan, aplikasi melewati penggambaran halaman dan tetap memeriksa pemutaran, timer, serta koneksi. Frekuensi pemeriksaan meningkat menjelang akhir lagu, pengulangan A–B, dan selama crossfade.

### Playlist Folder dan Listening Statistics

- Klik ikon folder di sebelah **Playlists** pada sidebar atau di **Library > Playlists**. Klik kanan playlist lokal atau YouTube untuk memasukkannya ke folder baru atau folder yang sudah ada. Klik nama folder untuk membuka atau melipatnya. Klik kanan folder untuk mengganti nama atau menghapusnya. Menghapus folder mengembalikan playlist ke daftar utama.
- Pengelompokan ini disimpan di perangkat. Aplikasi memakai ID playlist YouTube untuk mengingat folder saat kamu masuk lagi. Playlist YouTube hanya terlihat saat terhubung dan sudah masuk. Isi playlist di akun YouTube tetap sama.
- Di **Library > Listening Statistics**, pilih **7 hari**, **30 hari**, atau **Semua waktu**. Arahkan kursor ke grafik untuk melihat durasi. Klik salah satu dari lima lagu teratas untuk memutar daftar teratas mulai dari lagu pilihanmu.
- Statistik memakai waktu pemutaran yang benar-benar berjalan. Satu pemutaran tercatat setelah 30 detik atau setengah durasi lagu pendek. Data harian dihitung sejak v0.27.0 dan disimpan dalam rentang 30 hari. **Semua waktu** tetap menyertakan data lama dari Aga Dev Wrapped. Grafik bulanan di tampilan ini menjumlahkan bulan yang sama dari seluruh tahun.

### Animated Transitions di Liquid Glass V2

Pilih **Settings > Tampilan aplikasi > Liquid Glass V2** untuk menampilkan sakelar **Animated Transitions**. Fitur ini aktif secara bawaan. Sorotan menu dan isi halaman bertransisi singkat ketika berpindah halaman, tab Library, atau tab Smart Queue. Animasi mengikuti pengaturan Adaptive FPS dan berhenti ketika aplikasi kehilangan fokus, diminimalkan, atau masuk Gaming Mode. Tampilan Default, Liquid Glass V1, dan Dynamic Island memakai perilaku sebelumnya.

### Now Playing di Liquid Glass V2

Pilih **Settings → Tampilan aplikasi → Liquid Glass V2** lalu klik sampul di bilah pemutar. Klik panah di kiri atas untuk kembali. Ikon hati di samping judul menambah atau menghapus lagu dari Favorites. Klik kanan sampul untuk membuka menu lagu. Video yang tersedia tetap diputar otomatis sesuai jenis lagu dan mendukung Cinema Mode.

Panel **Lyrics** bisa digulir tanpa menggeser sampul atau video. Klik baris lirik bertanda waktu untuk berpindah ke bagian tersebut. Pilih **Atur lirik** untuk mengatur offset, sinkronisasi manual, atau bacaan Latin. Informasi sumber dan tombol **Cari ulang** tersedia sesuai jenis lirik dan koneksi.

Jika lirik tidak ditemukan, **Up next** menampilkan hingga tiga lagu berikutnya dari antrean. Klik judul untuk memutar lagu tersebut. Saat Smart Queue terbuka, daftar ini hanya ditampilkan di Smart Queue.

### Adaptive FPS V2

Pilih **Settings → Tampilan aplikasi → Liquid Glass V2**. Di **Settings → Performa**, **Adaptive FPS V2** aktif secara bawaan untuk tema ini. Matikan untuk memakai frekuensi sebelumnya. Pilihan ini tersimpan terpisah dari **Adaptive GPU Rendering** dan **Gaming Mode**.

Saat kamu berinteraksi, indikator lagu dan latar Now Playing menargetkan 30 pembaruan per detik. Setelah 1,25 detik tanpa interaksi, animasi rutin turun ke maksimal 15 pembaruan per detik. Saat jendela kehilangan fokus, targetnya 5 pembaruan per detik. Saat pemutar dijeda dan tampilan statis, fitur ini tidak menjadwalkan frame tambahan.

Input, perpindahan baris lirik, hasil pekerjaan latar, dan batas waktu pemutaran bisa memicu pembaruan lebih awal. Angka di **Performance Monitor** menunjukkan laju aktual. Arahkan kursor ke monitor untuk melihat mode yang sedang digunakan. Default, Liquid Glass V1, Mini Player, Cinema Mode, dan Dynamic Island tetap memakai pengaturan sebelumnya.

## Dynamic Island

Di **Settings → Dynamic Island**, **Gunakan tema khusus** mati secara bawaan. Aksen mengikuti sampul lagu, atau warna aplikasi jika sampul belum tersedia. Aktifkan untuk memilih **Laut**, **Beri**, **Krem** atau **Kustom**. Pada Kustom, klik warna **Latar** dan **Aksen** untuk mengubahnya. Pratinjau mengikuti kepekatan latar dan teks berubah menjadi terang atau gelap mengikuti warna latar. Mematikan tema khusus mempertahankan pilihan terakhir. **Pulihkan bawaan** menghapus pilihan warna dan kembali ke mode otomatis.

Agar perpindahan cepat tetap lancar, aplikasi mempertahankan wallpaper dan sampul yang sudah dimuat selama satu detik saat masuk Dynamic Island. Setelah itu gambar halaman utama dilepas dan pemuat sampul berhenti saat selesai. Ikon kecil sidebar dan data huruf yang masih ringan bisa digunakan lagi saat kembali ke jendela utama. Ketika lagu berganti, satu tugas memuat sampul sesuai ukuran pil lalu berhenti.

Library menata baris di sekitar bagian daftar yang terlihat. Memutar lagu tetap memakai urutan daftar penuh sesuai filter. Tampilan lirik menyimpan ukuran baris selama teks, font dan lebar panel sama. Posisi putar dan offset tetap menentukan baris aktif.

Arahkan kursor ke pil kecil untuk membuka kontrol. Atur volume melalui pintasan keyboard atau penggeser di pemutar utama. Kontrol ini hanya mengubah suara aplikasi.

Klik ikon pil di bar pemutar (atau Ctrl+I). Jendela menjadi pil kecil yang selalu di atas, berisi cover, judul, tombol putar dan baris lirik yang sedang dinyanyikan. Tombol garis menyalakan atau mematikan lirik. Seret bagian kosong untuk memindahkan; posisinya diingat. Kembali dengan tombol restore, Esc atau Ctrl+I. Game fullscreen eksklusif tetap menutupinya; pakai mode borderless/windowed.

0.12.1: cover di halaman lirik dimuat dalam resolusi tinggi (sampai 640 px).

## Video otomatis di Now Playing (Windows)

Saat video YouTube diputar, buka **Now Playing**. Pemutar YouTube muncul otomatis di sisi kiri, dengan lirik di kanan jika tersedia. Lagu YouTube Music, file lokal dan pemutaran offline tetap memakai sampul. Untuk koleksi lama, Agadev Music memeriksa jenis item dari metadata YouTube Music. Jika jenisnya belum diketahui, sampul tetap terlihat.

WebView2 hanya dimuat saat video perlu ditampilkan. Setelah siap, pemutar YouTube mengambil alih suara dan posisi putar. Kontrol putar, jeda, volume, dan waktu di bawah tetap dapat digunakan. Equalizer aplikasi bekerja pada audio native. Jika video diblokir atau gagal dimuat, audio native tetap tersedia. Menutup Now Playing, membuka mini player atau Dynamic Island mengembalikan pemutaran ke audio native dari posisi terakhir. Mode video membutuhkan koneksi internet, termasuk saat audio sudah ada di cache.

### Cinema Mode

Saat video aktif di **Now Playing**, klik **Cinema Mode** di samping **Close** atau tekan **F11**. Pemutar yang sama akan memenuhi layar tanpa memulai ulang video. Bilah atas berisi judul, artis, kontrol pemutaran, dan tombol **Exit Cinema**. Bilah menghilang setelah 2,5 detik tanpa interaksi. Gerakkan mouse untuk menampilkannya kembali.

Tekan **Esc**, **F11**, atau klik **Exit Cinema** untuk kembali ke Now Playing. Pintasan aplikasi bisa diubah lewat **Settings → Pintasan keyboard → Cinema Mode**. Jika fokus berada di dalam video, gunakan **Esc** untuk keluar. Cinema Mode akan ditutup jika video berakhir, pemutaran beralih ke audio, atau kamu membuka mini player maupun Dynamic Island. Lagu dengan sampul tetap memakai tampilan biasa.

## Discord Rich Presence

Buka **Settings → Discord Rich Presence** dan klik sakelar **ON/OFF**. Pilihan langsung disimpan dan tetap berlaku saat aplikasi dibuka kembali. Sakelar hanya mengubah izin berbagi. Application ID dan format tampilan yang tersimpan tetap dipakai secara otomatis.

Saat **ON**, jalankan Discord desktop dan putar lagu. Dalam tampilan bawaan, daftar anggota menampilkan ikon musik dan judul lagu. Kartu profil menampilkan **Listening to Music**, judul, artis, dan waktu putar. Lagu online menggunakan sampul katalog atau thumbnail YouTube dan tombol **Play on Music** menuju lagu yang sama di YouTube Music. Discord hanya menampilkan tombol kepada pengguna lain.

Saat **OFF**, pemutar meminta Discord menghapus status yang sedang ditampilkan. Status juga dihapus saat lagu dijeda atau streaming sedang disambungkan kembali.

## Sign in with Google (0.11.0)

Setelah masuk, lihat bagian **Playlists** di sidebar, tepat di bawah **Name + Enter**. Playlist YouTube tampil setelah playlist lokal. Sampulnya menjadi gambar kecil dan latar lembut di belakang nama. Ikon merah menandai sumber YouTube. Jika sampul belum tersedia, aplikasi menampilkan ilustrasi piringan seperti di halaman playlist. Klik playlist untuk membuka isinya. Gulir daftar jika ruang terbatas. Buka **YouTube playlists** untuk memperbarui daftar.

Saat sesi Google masih aktif, aplikasi memuat ulang daftar ini di latar belakang saat dibuka. Pintasan YouTube hanya ada selama sesi berlangsung dan disembunyikan saat offline. Keluar dari akun tetap mempertahankan playlist lokal. Menampilkan pintasan tidak mengunduh lagu atau mengubah playlist di YouTube.

Klik **Sign in with Google**, login di jendela yang muncul, lalu semua playlist library YouTube Music (termasuk yang disimpan) dan Liked Music tampil di aplikasi. Perlu Microsoft Edge WebView2 (sudah ada di Windows 11) dan file WebView2Loader.dll di samping EXE. Memakai akun pertama (utama) di sesi itu; brand channel belum didukung. Google bisa mengakhiri sesi atau menolak login dari jendela tersemat.

0.10.1: streaming langsung kini benar-benar mulai sebelum lagu selesai dimuat. Alamat audio diminta langsung ke YouTube (identitas klien visionOS, seperti yt-dlp), dan yt-dlp hanya dipakai sebagai cadangan. Settings menampilkan cara dan lama lagu terakhir disiapkan. File yang sudah ada di cache tetap diputar dari cache.

## Audio saat komputer sibuk

Untuk streaming langsung, cache audio dan file lokal, Agadev menyiapkan sampel suara di thread terpisah. Di Windows, thread output WASAPI meminta penjadwalan **Audio** dari MMCSS. Pemutaran tetap berfungsi dengan penjadwalan bawaan jika layanan tersebut tidak tersedia. Pengaturan ini otomatis dan tidak mengubah prioritas proses lain.

Saat buffer penuh, pemutar punya cadangan sekitar 640 ms pada 44,1 atau 48 kHz stereo. Ruang sampelnya sekitar 240 KiB per lagu pada 48 kHz stereo. Saat crossfade, setiap lagu punya buffer sendiri. Format dan bitrate sumber tetap sama. Equalizer tetap bekerja di sisi output agar penyesuaian terdengar segera.

Jika data terlambat lebih lama dari cadangan, suara masih bisa terputus. Pemutar menahan posisi lagu selama menunggu, sehingga lirik dan progres mengikuti sampel yang diputar. Saat kamu melompat ke posisi lain, pemutar membuang sampel lama. Video yang tampil di halaman Now Playing menggunakan jalur WebView2 tersendiri.

## Logo aplikasi

Buka **Settings → Ganti logo** dan pilih gambar PNG, JPG, atau WebP. Logo langsung digunakan di sidebar dan ikon jendela. Aplikasi menyimpan salinan kecil sehingga file asal bisa dipindahkan. **Pulihkan bawaan** mengembalikan logo bawaan. Windows Explorer menampilkan ikon yang tertanam di berkas EXE.

## Pembaruan aplikasi

Buka **Settings → Periksa update**. Jika tersedia rilis Windows x64 yang lebih baru, klik **Update** untuk mengunduhnya, memverifikasi SHA-256, dan membuka kembali Agadev Music. Tombol **Update** hanya aktif saat rilis yang sesuai tersedia.

Repo privat memerlukan akun dengan akses baca yang sudah masuk melalui Git Credential Manager. Pemeriksaan mengambil rilis stabil terbaru dari [GitHub Releases](https://github.com/bubusky12/Agadev-Music/releases). Rilis menggunakan tag seperti `v0.16.0` dengan aset `agadev-music-windows-x64.exe`. Aset EXE digunakan untuk pembaruan. Paket ZIP digunakan untuk pemasangan portabel baru.

## Smart Session Refresh (0.30.0)

Saat server audio mengembalikan HTTP 403, Agadev otomatis meminta sesi streaming dan alamat audio baru untuk lagu yang sama. Fitur ini aktif pada jalur streaming langsung YouTube, termasuk saat membuka lagu dan melanjutkan dari posisi terakhir. Sesi login Google dan playlist tidak berubah.

Jika lagu sedang diputar, audio yang tersisa di buffer tetap berjalan. Sebelum melanjutkan dari bagian yang terputus, aplikasi mencocokkan ukuran dan bagian awal file audio. **Settings → Streaming Diagnostics** mencatat apakah data audio kembali masuk setelah sesi diperbarui.

Setiap pembukaan stream mendapat satu kesempatan memperbarui sesi. Jika akses tetap ditolak, pemutar berhenti mencoba otomatis dan mempertahankan posisi lagu. Tekan **Play** untuk mencoba lagi. Pembaruan sesi tidak menjamin semua lagu bisa diakses.

## Streaming Diagnostics (0.17.0)

Buka **Settings → Streaming Diagnostics** di bawah **Output audio**. Saat streaming langsung, panel menampilkan perkiraan cadangan audio, target buffer, durasi permintaan data terakhir, dan jumlah permintaan yang gagal pada buffer aktif. Cadangan dihitung dari data yang belum dibaca dan laju bit rata-rata. Durasi permintaan mencakup transfer data.

Jika lagu macet, pilih **Salin laporan** sebelum menutup aplikasi. Riwayat memuat hingga 50 kejadian terakhir selama sesi, termasuk waktu, posisi lagu, gangguan pengisian buffer, percobaan menyambung kembali, dan masalah output audio. **Bersihkan** menghapus riwayat tanpa menghentikan musik. Judul hanya tampil di panel. Laporan tidak menyertakan judul, jalur file, URL, atau kredensial. Laporan tidak dikirim otomatis.

Permintaan yang gagal bisa pulih sebelum suara terputus. Catatan menunjukkan gejala yang terdeteksi pemutar. Satu kejadian saja belum cukup untuk memastikan penyebab di jaringan, server, atau perangkat. Statistik buffer hanya tersedia untuk streaming audio langsung, termasuk saat menggunakan Dynamic Island.

## Streaming langsung dan folder cache (0.10.0)

Saat lagu dimuat, mulai diputar, atau beralih otomatis ke cache, halaman tetap bebas dari banner pemutaran rutin. Cara dan waktu penyiapan lagu terakhir bisa dilihat di **Settings → Pemutaran lagu online**. Jika audio gagal diputar atau koneksi terputus, pemberitahuan dan kontrol pemulihan tetap tersedia.

**Smart Audio Buffer** menyimpan bagian awal file dan bagian di sekitar posisi putar. Targetnya sekitar 15 detik ke belakang dan 45 detik ke depan, bergantung pada ukuran serta durasi lagu. Saat kamu melompat ke bagian yang sudah dilepas dari RAM, aplikasi mengambilnya lagi di latar belakang. Proses ini memerlukan koneksi dan bisa menimbulkan jeda singkat. Format, bitrate, dan proses decode audio tetap sama.

**Smart Prefetch** menyiapkan sekitar 12 detik awal lagu berikutnya (maksimal 256 KiB untuk buffer awal). Pemutar memperbesar buffer sekitar 6 detik sebelum crossfade atau pergantian lagu. Memilih **Next** langsung memperbesar buffer. Saat Repeat One atau pengulangan A–B aktif, pemutar melepas persiapan lagu lain. Pengaturan cache file tetap berlaku seperti sebelumnya.

Untuk sinkronisasi lirik, aplikasi memakai data yang tersedia di buffer. Kalau analisis vokal perlu membaca lebih jauh, aplikasi meminta potongan tambahan secara terpisah. Hal ini bisa menambah pemakaian data internet. Audio streaming langsung tetap diproses di RAM.

**Adaptive Audio Buffer V3** mulai dengan target 35 detik data di depan posisi baca. Setelah beberapa pengisian cepat, target turun ke 20 detik. Pengisian lambat atau gagal menaikkan target ke 60 atau 90 detik, dengan batas 1,5 MiB untuk data di depan posisi baca. Durasi cadangan aktual mengikuti bitrate sumber.

**Early Stream Recovery** meminta ulang data dari byte terakhir yang diterima ketika permintaan sebelumnya macet. Saat cadangan menipis, aplikasi memakai potongan lebih kecil dengan batas waktu empat detik. Data yang tersisa di buffer tetap mengalir ke pemutar selama proses ini. Jika cadangan habis, pemutar menyambung kembali dari posisi terakhir hingga enam kali dengan jeda bertahap sambil mempertahankan antrean. Kamu bisa menjeda pemulihan atau memilih lagu lain.

Untuk melewati waktu tunggu, klik **Coba lagi** di pemutar atau ikon panah melingkar di Dynamic Island. Ikon ini muncul di tempat animasi audio saat pemutar menunggu percobaan berikutnya atau setelah percobaan berjalan dua detik. **Pause** menghentikan pemulihan otomatis. **Play** melanjutkan dari posisi yang sama.

**Dismiss** menyembunyikan pemberitahuan selama proses pemulihan itu tanpa menghentikan percobaan. Jika koneksi tetap gagal, tekan **Lanjutkan**, **Play** di pemutar, atau **Play** pada lagu yang sama di Home atau pencarian untuk melanjutkan dari posisi terakhir. Jika mode offline aktif, nonaktifkan dulu sebelum melanjutkan streaming.

**Streaming langsung** aktif secara bawaan untuk instalasi baru dan profil yang belum menyimpan pilihan. Pengaturan yang sudah tersimpan tetap berlaku. Matikan opsi ini di **Settings > Pemutaran lagu online** untuk mengunduh audio ke cache sebelum memutarnya. Beberapa kegagalan saat membuka stream dapat memicu unduhan ke cache. Penolakan HTTP 403 pada permintaan audio tidak memicu unduhan otomatis. **Ganti folder** memindahkan cache ke subfolder agadev-cache. File lirik ikut dipindah, audio lama tetap di folder lama. File lirik kecil tetap disimpan meski mode streaming aktif.

## Lirik disinkronkan ke audio (0.9.0)

Aplikasi mengutamakan waktu baris dari YouTube Music untuk video yang sama, lalu LRCLIB, kemudian teks tanpa waktu. Sumbernya ditulis di atas lirik. Lirik lama tanpa waktu dapat dicari ulang saat online.

0.8.1: judul dan lirik Jepang, Mandarin, Korea dan Thai tidak lagi tampil sebagai kotak (memakai font bawaan Windows).

## Sinkron manual (0.8.0)

Untuk menyimpan waktu tiap kata, buka lirik, klik **Sinkronkan manual**, lalu tekan Enter tiap kali sebuah kata mulai dinyanyikan. Backspace mengulang kata terakhir, Spasi menjeda, **Simpan** menyimpan sebagai Enhanced LRC. Boleh hanya sebagian baris. Untuk file milikmu, .lrc disimpan di samping file lagu (yang lama disalin ke .lrc.bak).

## Animasi lirik (0.7.0)

Baris aktif langsung tampil dengan kontras penuh. Baris lainnya lebih redup. Dalam mode gelap, warna latar mengikuti warna sampul. Lirik menggunakan Inter ExtraBold (SIL OFL, lihat assets/LICENSE-inter.txt).

## Lirik (0.6.0)

Lirik dicari otomatis: lirik tersinkron per baris dari [LRCLIB](https://lrclib.net), jika tidak ada dipakai lirik teks dari YouTube Music. File .lrc/.txt milikmu tetap diprioritaskan. Klik baris untuk lompat ke bagian itu, atur Offset jika waktunya meleset, atau **Cari ulang**. Tidak semua lagu tersedia.

## Baru di 0.5.0: putar lagu langsung

1. Taruh `agadev-music.exe`, `setup-youtube.bat` dan `setup-youtube.ps1` di satu folder.
2. Klik dua kali `setup-youtube.bat` sekali saja. Skrip mengunduh yt-dlp dan Deno resmi dan memeriksa SHA-256.
3. Buka aplikasi lalu klik lagu. Audio diunduh ke cache (beberapa detik) kemudian diputar di dalam aplikasi.

Jika suatu saat lagu gagal diputar, jalankan `setup-youtube.bat` lagi untuk memperbarui. File lokal yang cocok tetap diprioritaskan. Cache ada di folder `stream-cache` di samping library.json, dibatasi sekitar 1 GB. Lagu yang masih ada di cache bisa diputar offline. Kualitas AAC sekitar 128 kbps. Login Google di aplikasi tidak dipakai untuk pemutaran, jadi lagu khusus Premium atau berbatas usia bisa gagal. Mengunduh audio di luar pemutar resmi tidak diizinkan Ketentuan Layanan YouTube; pakai untuk keperluan pribadi dengan risiko sendiri.

M4A/MP4 lokal yang dulu membuat aplikasi crash sekarang bisa diputar.

Klien desktop musik independen yang ditulis dalam Rust dengan egui dan rodio. Kode Agadev Music (sebelumnya Nocturne RS) dikembangkan dari versi 0.1.0. Untuk versi ini, saya mempelajari struktur layar, perilaku dan protokol metadata [ytm-rs / Aeri](https://github.com/grapedjuice/ytm-rs), termasuk modul shell, pages, ytm dan ytmapi. Arsip ini tidak menyertakan executable, installer, kode modul, merek atau aset Aeri. Desain dan alur dibuat mendekati referensi dengan identitas Agadev Music.

## Beralih dari Nocturne RS

Tutup versi lama, ekstrak paket baru di folder lain, lalu jalankan EXE yang baru. Keduanya memakai direktori data lama NocturneRS yang sama untuk menjaga koleksi dan pengaturan. Jangan menjalankan kedua versi secara bersamaan. Cadangkan library.json lebih dahulu. Versi 0.2.0 tidak mengenali tautan yang disimpan oleh 0.2.1 dan bisa menghilangkannya saat menulis ulang data. Hash EXE versi sebelumnya tidak berlaku untuk pembaruan ini.

## Mulai di Windows 64-bit

1. Ekstrak arsip portable dan baca SECURITY.md. Program tidak memerlukan instalasi atau hak administrator. EXE belum ditandatangani.
2. Jalankan agadev-music.exe. Mode online memuat metadata beranda dan gambar sampul dari YouTube Music. Untuk mulai tanpa koneksi katalog, buka PowerShell di folder hasil ekstraksi dan jalankan perintah di bawah.
3. Gunakan **Import folder** untuk menambahkan koleksi musik milikmu sekaligus, atau Ctrl+O / drag-and-drop untuk memilih file audio. Pilih Library kemudian Play. File asli tetap di tempat semula.

```powershell
.\agadev-music.exe --offline
```

Jika kamu ingin memeriksa perubahan sebelum menjalankan program, unduh arsip source. Lihat bagian build mandiri di bawah.

## Perubahan 0.4.0

- Klik lagu katalog untuk memutar file yang sudah ditautkan atau satu file yang cocok di koleksi. Judul dan artis harus cocok agar file dapat dipilih otomatis.
- Antrean mengikuti urutan file yang cocok di halaman katalog. Saat aplikasi memerlukan pilihan, dialog menampilkan file lokal dan tautan YouTube Music.

## Perubahan 0.3.0

- Nama aplikasi, nama EXE, ikon jendela/taskbar dan ikon Explorer berubah. Foto ikon menggunakan salinan foto yang diberikan pengguna, dipotong persegi tanpa perubahan wajah.
- Import folder memindai folder yang dipilih beserta subfolder di thread terpisah; dibatasi 5.000 trek atau 100.000 entri per pemindaian, melewati symlink/junction dan duplikat. Tidak memindai otomatis.

## Katalog dan pemutaran

- Home menampilkan katalog publik, filter suasana, riwayat lokal dan pilihan musik dari artis yang sering diputar atau disukai. Bagian terakhir hanya muncul jika koleksi lokal berisi lagu lain dari artis terkait.
- Explore menyediakan New releases, Charts, Musik Untukmu, Recently Discovered, dan Artist Mix. Region awal ID dapat diubah di Settings. Pencarian umum dan kategori Songs, Albums, Artists, Playlists dan Videos memakai endpoint metadata YouTube Music WEB_REMIX tanpa API key. Ini antarmuka internal yang dapat berubah. Hasil dan urutan dapat berbeda menurut wilayah, waktu, versi klien atau respons layanan.
- Klik kartu untuk membuka isi album, artis atau playlist. Kamu juga dapat menempel tautan HTTPS playlist, browse atau channel YouTube ke kolom pencarian. Ctrl+K memfokuskan kolom pencarian dan F5 memuat ulang.
- Agadev mencocokkan judul dan artis dengan metadata koleksi atau nama file berformat `Artis - Judul`. Mode offline mematikan koneksi ke katalog.
- Klik kiri untuk memutar lagu. Klik kanan untuk membuka **Play Next**, **Add to queue**, dan opsi lagu lainnya.
- Katalog publik menampilkan halaman pertama, maksimal 200 kartu unik per respons. Pada akun, tiap daftar dibatasi hingga 500 entri. Pencarian opsional YouTube Data API v3 tersedia setelah memasukkan key milikmu di Settings. Key juga bisa dibaca dari variabel AGADEV_YOUTUBE_API_KEY (nama variabel NOCTURNE_YOUTUBE_API_KEY lama masih diterima).

## Akun Google opsional

Untuk membuka playlist pribadi dan lagu yang kamu sukai, pilih **Settings → Google account → Sign in with Google**. Selesaikan login di jendela Google. **Playlist saya** dan **Lagu disukai** membuka koleksi YouTube Music. WebView2 menyimpan sesi di komputer ini sampai kamu memilih **Sign out**.

## Koleksi dan kontrol

- Library mengelompokkan lagu, artis, album dan playlist. Ketik nama playlist di sidebar dan tekan Enter. Gunakan More untuk memasukkan lagu, mengubah urutan, atau menambah antrean. Like menandai favorit lokal. Menghapus playlist tidak menghapus file audio.
- Space untuk play/pause, Ctrl+panah kiri/kanan untuk sebelumnya/berikutnya, tombol di pojok kanan bawah untuk mini player dan kembali ke jendela normal. Klik bar waktu untuk berpindah posisi jika format mendukung seek. Kontrol keyboard bekerja saat jendela aktif.
- Sound memiliki EQ 10 band dan 4 preset, timer tidur, loop A–B serta crossfade 0–12 detik. Crossfade memerlukan durasi yang diketahui dan lagu berikutnya di antrean, dibatasi setengah durasi lagu. Beberapa perangkat atau codec dapat menunda perpindahan.
- Klik nama lagu di bar bawah untuk membuka Now playing. Letakkan file dengan nama dasar yang sama, misalnya audio.flac dan audio.lrc atau audio.txt. Lirik dibaca dari file pendamping atau tag Lyrics. LRC dan Enhanced LRC sama-sama menampilkan sorotan per baris. Offset disimpan per lagu.
- Metadata disimpan di library.json pada direktori data pengguna yang ditampilkan di Settings. Cadangkan file ini sebelum memakai versi baru jika kamu sudah memiliki koleksi 0.1.0.

## Build mandiri

Pasang Rust stable dari https://rustup.rs/. Untuk Windows MSVC, gunakan Visual Studio Build Tools dengan Desktop development with C++ dan Windows SDK. Buka Developer PowerShell agar rc.exe tersedia, di folder yang berisi Cargo.toml. Untuk target Windows GNU, gunakan windres MinGW-w64 (konfigurasi opsional melalui WINDRES). Ikon dikompilasi ke EXE oleh build.rs.

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\agadev-music.exe --offline
```

Build pertama membutuhkan akses ke crates.io. Untuk pengujian katalog online opsional gunakan perintah berikut.

```powershell
cargo test --locked live_ -- --ignored --nocapture
```

Linux Debian/Ubuntu memerlukan kompiler C, pkg-config, libasound2-dev dan dukungan grafis X11 atau Wayland. Dialog file Linux memakai portal XDG. macOS belum diuji.

## Batas versi ini

Lagu online memerlukan yt-dlp dan Deno. Casting, integrasi Last.fm, jam bersama, pemisahan vokal dan pasar tema belum tersedia. Sebagian karakter di metadata mungkin tidak tampil jika font bawaan tidak mendukungnya. Lihat SECURITY.md untuk catatan privasi.
