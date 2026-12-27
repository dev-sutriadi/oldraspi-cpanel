# Ruztpi Control Panel (`rcontrol`)

Control Panel ringan bergaya Windows NT klasik untuk **Raspberry Pi 1** (ARMv6, 256–512 MB RAM) dengan
Alpine Linux 3.25 armhf dan X11. Ditulis dalam Rust dan digambar oleh CPU, tanpa GTK atau Qt.
Nama programnya `rcontrol`.

![Control Panel dengan jendela Jaringan, Layar, dan Suara](docs/tampilan.png)

![Layar sambutan saat pertama menyala](docs/sambutan.png)

**Status:** pratinjau. Sudah diuji di Alpine 3.25 x86_64 dan di emulator ARM1176, **belum** di Raspberry Pi asli.

## Isi

| Ikon | Yang bisa diatur | Hak root |
|---|---|---|
| Layar | Warna latar, waktu layar mati, resolusi | Hanya resolusi |
| Jaringan | Status adaptor, DHCP atau alamat IP tetap, DNS, melihat dan mematikan IPv6 | Ya |
| Suara | Perangkat keluaran, volume, bisu, nada uji, menyalakan suara bawaan Pi | Hanya menyalakan suara bawaan |
| Printer | Pasang printer Wi-Fi/LAN atau USB, halaman uji, printer bawaan, antrean | Pasang dan hapus |
| Pengguna | Kata sandi, tambah dan hapus akun, hak administrator, masuk otomatis | Ya, kecuali kata sandi sendiri |
| Waktu | Zona waktu, sinkronisasi otomatis (chrony), atau atur jam sendiri | Ya |
| Regional | Format angka, mata uang, tanggal, dan jam per wilayah | Tidak |
| Mouse/Keyboard | Tata letak (bisa dua, ganti dengan Alt+Shift: Arab, Rusia, Yunani), pengulangan tombol, kecepatan mouse, tangan kiri | Tidak |
| Boot | Memori grafis (`gpu_mem`), driver video (firmware atau KMS), overclock Pi 1, bingkai overscan | Ya |
| Programs | Membuka APK Manager (`rapk`): pasang dan hapus aplikasi | Diurus APK Manager |
| Disk | Membuka Ruztpi Disk (`rdisk`): kartu SD, USB, partisi | Diurus Ruztpi Disk |
| Sistem | Info komputer, versi, memori, penyimpanan, nama komputer, SSH | Ya |

Administrator terakhir tidak bisa dihapus atau dicabut haknya. Akun sendiri dan akun yang masuk otomatis tidak bisa
dihapus. Nama komputer baru berlaku setelah mulai ulang.

## Layar sambutan

`rcontrol welcome [AKUN [KATA_SANDI_BAWAAN]]` (dijalankan sebagai root, akun bawaan `pi`) menanyakan nama, kata sandi, zona waktu, dan
tata letak papan ketik. Tidak perlu window manager, jadi image bisa menjalankannya sebelum ada yang masuk:

```sh
xinit /usr/bin/rcontrol welcome -- -nolisten tcp vt1
```

Bila `KATA_SANDI_BAWAAN` diberikan, jendela menampilkannya dan isian kata sandi boleh dikosongkan untuk tetap
memakainya. Akunnya harus sudah punya kata sandi. Tanpa itu, kata sandi baru wajib diisi.

Programnya keluar 0 hanya bila setelan sudah diterapkan, lalu menulis `/etc/rcontrol/welcome-done`.

## Memakai

```sh
rcontrol                              # jendela ikon
rcontrol display | network | sound | printer | users | datetime | region | input | system | boot   # satu bagian
rcontrol --restore                    # terapkan lagi setelan tersimpan, dijalankan saat login
```

Semua bisa dipakai dengan keyboard: Tab, panah, Spasi, Enter, dan Esc. Bahasanya Indonesia, atau Inggris bila
`LANG` diawali `en`.

### Printer

**Cari printer** di bagian Printer memindai jaringan lokal dan menampilkan alamat IP yang punya port cetak, tanpa
perlu kata sandi. Nama model muncul setelah CUPS terpasang. Pilih satu lalu klik **Pasang**; untuk printer USB, biarkan
alamat IP kosong. **Pasang** memasang CUPS dan driver Epson ESC/P-R saat pertama dipakai, dan menjadikan printer itu
bawaan dengan kertas A4. Printer merek lain dipasang tanpa
driver bila mendukung IPP Everywhere. Driver Epson perlu paket `epson-inkjet-printer-escpr` dari apkrepo; yang dari
Alpine 3.25 menghasilkan halaman kosong dengan CUPS 2.4.21.

Yang dibutuhkan di Alpine: `font-dejavu`, `alsa-utils`, `tzdata`, `setxkbmap`, `xset`, dan `sudo-rs` (atau `sudo`).
`chrony` diperlukan untuk sinkronisasi jam. Paketnya ada di [apkrepo](https://github.com/dev-sutriadi/apkrepo).

`rcontrol --restore` menerapkan lagi setelan tersimpan. Di IceWM baris itu ditambahkan sendiri ke
`~/.icewm/startup`; `rdesk --wm` menjalankannya sejak versi 0.6.0.

## Berkas yang diubah

| Berkas | Isi |
|---|---|
| `~/.icewm/prefoverride` | Baris `DesktopBackgroundColor` |
| `~/.icewm/startup` | Baris `rcontrol --restore &` |
| `~/.config/rcontrol/settings.conf` | Waktu layar mati, latar, volume, papan ketik, dan mouse |
| `~/.config/ruztpi/region.conf` | Format regional, dibaca aplikasi Ruztpi |
| `~/.asoundrc` | Blok `rcontrol sound`: perangkat suara utama |
| `/etc/network/interfaces` | Bagian IPv4 adaptor yang dipilih. Versi pertama disimpan di `interfaces.sebelum-rcontrol` |
| `/etc/modprobe.d/ruztpi-ipv6.conf` | Hanya ada selama IPv6 dimatikan |
| `/etc/resolv.conf` | Server DNS, bila alamat IP ditentukan sendiri |
| `/boot/usercfg.txt` | Blok `rcontrol display`, `rcontrol audio`, dan `rcontrol boot`. Baris lama untuk setelan yang diubah diberi awalan `#rcontrol#` |
| `/boot/cmdline.txt` | `snd_bcm2835.enable_hdmi=0` selama driver video KMS; isi sebelumnya di `cmdline.txt.bak` |
| `/boot/usercfg.txt.bak`, `.sebelum-rcontrol` | Isi sebelum perubahan terakhir, dan sebelum perubahan pertama |
| `/etc/passwd`, `/etc/group`, `/etc/shadow` | Akun, lewat `adduser`, `deluser`, `addgroup`, `delgroup`, `chpasswd` |
| `/usr/local/bin/autologin` | Akun yang masuk otomatis |
| `/etc/localtime`, `/etc/timezone` | Zona waktu |
| `/etc/hostname`, `/etc/hosts` | Nama komputer |
| `/etc/X11/xorg.conf.d/30-rcontrol-keyboard.conf` | Tata letak papan ketik, dari layar sambutan |

Bila setelan jaringan baru gagal diterapkan, berkas lama dikembalikan.

**Layar kosong setelah mengganti resolusi?** Buka kartu SD di komputer lain dan hapus blok `rcontrol display` di
`usercfg.txt`.

Jendela Boot juga bisa membuka `usercfg.txt`, `config.txt`, atau `cmdline.txt` di Ruztpi Text Editor (`rpad`).
Yang diedit adalah salinannya; setelah disimpan dan editor ditutup, `rcontrol` meminta konfirmasi lalu menyimpannya
ke `/boot`, dengan isi lama di berkas `.bak`. `cmdline.txt` ditolak bila bukan satu baris berisi `root=`.

**Pi tidak menyala setelah mengubah setelan Boot?** Buka partisi `PI1BOOT` di komputer lain, lalu salin
`usercfg.txt.bak` menjadi `usercfg.txt`. Selama Pi masih menyala, tombol **Kembalikan setelan sebelumnya**
melakukan hal yang sama.

## Hak root

Jendelanya selalu berjalan sebagai pengguna biasa. Untuk perubahan yang butuh root, `rcontrol` meminta kata sandi dan
menjalankan dirinya lewat `sudo` sebagai `rcontrol --helper`. Kata sandi dikirim lewat masukan standar, jadi tidak
tersimpan dan tidak muncul di daftar proses. Bagian itu ([src/helper.rs](src/helper.rs)) hanya menerima beberapa
permintaan yang nilainya diperiksa dulu.

Dialog kata sandinya dipakai bersama aplikasi Ruztpi lain
([oldraspi-common](https://github.com/dev-sutriadi/oldraspi-common)). Bila **Ingat selama aplikasi terbuka** dicentang,
kata sandi disimpan di memori jendela itu saja (tiap bagian Control Panel punya jendela sendiri), tidak pernah ke
berkas, dan dibuang begitu jendela ditutup atau `sudo` menolaknya.

## Membangun

```sh
cargo test
rustup target add arm-unknown-linux-musleabihf
cargo build --release --target arm-unknown-linux-musleabihf
```

Hasilnya biner statis ARMv6 sekitar 830 KB, tanpa perlu kompilator C tambahan.

## Kaitan dengan repo lain

Repo ini memuat kode, tes, dan rilis aplikasinya. Resep paket ada di
[apkrepo](https://github.com/dev-sutriadi/apkrepo), image di [ruztpi-os](https://github.com/sutriadi/ruztpi-os), dan
arsitektur serta daftar aplikasi di [oldraspi-desktop](https://github.com/dev-sutriadi/oldraspi-desktop).
