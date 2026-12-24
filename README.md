# Ruztpi Control Panel (`rcontrol`)

Control Panel ringan bergaya Windows NT klasik untuk **Raspberry Pi 1** (ARMv6, 256–512 MB RAM) dengan
Alpine Linux 3.25 armhf, X11, dan IceWM. Ditulis dalam Rust dan digambar oleh CPU, tanpa GTK atau Qt.
Nama programnya `rcontrol`.

![Control Panel dengan jendela Jaringan, Layar, dan Suara](docs/tampilan.png)

**Status:** pratinjau. Sudah diuji di Alpine 3.25 x86_64 dan di emulator ARM1176, **belum** di Raspberry Pi asli.

## Isi

| Ikon | Yang bisa diatur | Hak root |
|---|---|---|
| Layar | Warna latar, waktu layar mati, resolusi | Hanya resolusi |
| Jaringan | Status adaptor, DHCP atau alamat IP tetap, DNS | Ya |
| Suara | Perangkat keluaran, volume, bisu, nada uji, menyalakan suara bawaan Pi | Hanya menyalakan suara bawaan |

Berikutnya: Tanggal dan waktu, Mouse dan keyboard, Program (apk), dan Sistem.

## Memakai

```sh
rcontrol                              # jendela ikon
rcontrol display | network | sound    # langsung ke satu bagian
rcontrol --restore                    # terapkan lagi setelan tersimpan, dijalankan saat login
```

Semua bisa dipakai dengan keyboard: Tab, panah, Spasi, Enter, dan Esc. Bahasanya Indonesia, atau Inggris bila
`LANG` diawali `en`.

Yang dibutuhkan di Alpine: `font-dejavu`, `alsa-utils`, dan `sudo-rs` (atau `sudo`). Semuanya sudah ada di image
[raspi-lite](https://github.com/sutriadi/raspi-lite).

## Berkas yang diubah

| Berkas | Isi |
|---|---|
| `~/.icewm/prefoverride` | Baris `DesktopBackgroundColor` |
| `~/.icewm/startup` | Baris `rcontrol --restore &` |
| `~/.config/rcontrol/settings.conf` | Waktu layar mati dan volume |
| `~/.asoundrc` | Blok `rcontrol sound`: perangkat suara utama |
| `/etc/network/interfaces` | Bagian IPv4 adaptor yang dipilih. Versi pertama disimpan di `interfaces.sebelum-rcontrol` |
| `/etc/resolv.conf` | Server DNS, bila alamat IP ditentukan sendiri |
| `/boot/usercfg.txt` | Blok `rcontrol display` dan `rcontrol audio` |

Bila setelan jaringan baru gagal diterapkan, berkas lama dikembalikan.

**Layar kosong setelah mengganti resolusi?** Buka kartu SD di komputer lain dan hapus blok `rcontrol display` di
`usercfg.txt`.

## Hak root

Jendelanya selalu berjalan sebagai pengguna biasa. Untuk perubahan yang butuh root, `rcontrol` meminta kata sandi dan
menjalankan dirinya lewat `sudo` sebagai `rcontrol --helper`. Kata sandi dikirim lewat masukan standar, jadi tidak
tersimpan dan tidak muncul di daftar proses. Bagian itu ([src/helper.rs](src/helper.rs)) hanya menerima beberapa
permintaan yang nilainya diperiksa dulu.

## Membangun

```sh
cargo test
rustup target add arm-unknown-linux-musleabihf
cargo build --release --target arm-unknown-linux-musleabihf
```

Hasilnya biner statis ARMv6 sekitar 830 KB, tanpa perlu kompilator C tambahan.

## Kaitan dengan repo lain

Repo ini memuat kode, tes, dan rilis aplikasinya. Resep paket ada di
[apkrepo](https://github.com/dev-sutriadi/apkrepo), image di [raspi-lite](https://github.com/sutriadi/raspi-lite), dan
arsitektur serta daftar aplikasi di [oldraspi-desktop](https://github.com/dev-sutriadi/oldraspi-desktop).
