<div align="center">

# WinMint

**Bilgisayarınızın şu anki hâlini kurulabilir bir Windows ISO'suna çevirir: Office, programlarınız ve ayarlarınız içinde gelir.**

![License: MIT](https://img.shields.io/badge/license-MIT-blue)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)

[English](README.md) | Türkçe

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/winmint-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/winmint-light.webp">
  <img src="docs/images/winmint-dark.webp" alt="Kendi hazır Windows ISO’nuzu yapma sayfası: dört adım ve düğme" width="860">
</picture>

</div>

Format attınız, Windows'u kurdunuz. Sıra Office'te, WinRAR'da, tarayıcıda, sürücülerde, ayarlarda: yarım gün gitti. WinMint
ile bilgisayarı **bir kez** hazırlarsınız. WinMint o Windows'u, tam o anki hâliyle, tek bir `.iso` dosyasına çevirir; nereye
kurarsanız kurun Windows bıraktığınız gibi açılır.

## Kendi Windows ISO'nuz, dört adımda

1. **Bilgisayarınızı istediğiniz gibi hazırlayın:** programlar, güncellemeler, ayarlar.
2. WinMint'te **Kendi ISO'nuzu Yapın**'ı seçip **ISO'yu Yap**'a basın. Bu sırada çalışmaya devam edebilirsiniz.
3. **ISO'yu [Ventoy](https://www.ventoy.net)'lu belleğinize**, öbürlerinin yanına kopyalayın ya da WinMint ile USB belleğe
   yazdırın.
4. **Bilgisayarı bellekten başlatıp diski seçin** (o diskin içi silinir). Ürün anahtarı sayfası yok, hesap açma yok, tek tek program kurma yok.

ISO'nun içinde hesaplarınız, şifreleriniz ve dosyalarınız da vardır: kendi bilgisayarlarınız içindir, başkasına vermeyin.
Her şey kendi bilgisayarınızda olur, hiçbir yere yüklenmez.

> Bu sayfadaki görüntülerde uydurma bir bilgisayar var. Arayüz Türkçe ve İngilizcedir.

> **Gerçekten denendi.** Tam bir Windows 11, Defender açıkken ve çalışırken ISO'ya çevrildi, WinMint'in yazdığı USB bellekten boş
> bir diske kuruldu ve açıldı. Nokta ekleme ve iş yarıdayken elektriğin kesilmesi de sanal makinelerde denendi. Ventoy ISO'ları
> kendi yöntemiyle başlatır ve henüz denenmedi: ISO oradan açılmazsa **USB'ye Yaz**'ı kullanın. Siz de ISO'nuzu ihtiyaç duymadan
> önce bir kez deneyin ve hiçbir şeyin tek kopyasını ona bırakmayın.

## Öne çıkanlar

- **Siz çalışırken yedek.** Diskin anlık kopyası alınır; hiçbir şeyi kapatmanız, yeniden başlatmanız gerekmez. Sonuç tek bir
  sıradan `.wim` dosyasıdır. Sonraki noktalar aynı dosyaya eklenir, yalnızca değişenler yer kaplar.
- **Kendi başına açılan ISO.** Bilgisayarınızın kendi kurtarma ortamından yapılır, içinde küçük bir kurulum ekranı vardır. Boş
  bir bilgisayarı başlatır (UEFI ya da eski BIOS) ve Windows'unuzu diskine kurar. Microsoft'un ISO'su gerekmez.
- **Yeni diske ya da başka bilgisayara.** Bölümler, önyükleme dosyaları, kurtarma ortamı ve kayıt defterinde eski donanıma
  ait kalanlar halledilir. Sürücü eklenebilir.
- **İçine bakın.** Yedeği klasör gibi açın, içinden tek tek dosya alın.
- **Neyin girmeyeceğini siz seçin.** Şifreler, tarayıcılar, sohbetler, Wi-Fi ağları, kişisel dosyalar ve fazlası tek tek dışarıda
  bırakılabilir.
- **Soruları yanıtlanmış temiz Windows.** Microsoft'un kendi ISO'su ve sizin yanıtlarınız: dil, saat dilimi, hesap, gizlilik,
  istediğiniz programlar; istemediğiniz uygulamalar olmadan. Kurulum hangi diske kurulacağını yine sorar: ona WinMint karışmaz.
  Kayıtlı lisansı olmayan bir bilgisayarda ürün anahtarını ve sürümü de sorar.
- **Güvenilir USB bellek.** Yazılan her dosya bellekten geri okunur: yıpranmış ya da sahte bellek hemen belli olur.
- **Bakım tek yerde.** Sistem dosyaları, disk denetimi, başlatma onarımı, takılan güncellemeler, güncellemeleri duraklatma,
  programlar, sürücüler, Defender, pil raporu.
- **Baştan dikkatli.** Pencere yönetici yetkisi olmadan çalışır; yetki isteyen işi, Windows'un size sorduğu bir yardımcı yapar.
  Bir disk ancak içindekileri gördükten ve anladığınızı işaretledikten sonra silinir. Durdurulan ya da elektrik kesilince
  yarıda kalan iş toparlanır.
- **İki tasarım**, Neumorfik ve Cam; ikisi de açık, koyu ya da sistem temasında, on vurgu rengiyle.
- **Komut satırı**: betikler ve yapay zekâ araçları için (`--cli`, JSON Lines). Hiçbir zaman disk silmez.

## Kurulum

**Resmî sürüm.** `WinMint.exe` dosyasını [macik.com.tr](https://macik.com.tr) adresinden indirin. Tek dosyadır, kurulum
istemez. Güncellemeler yerine yazabilsin diye yazma izniniz olan bir klasöre koyun (örneğin Masaüstü). Microsoft Edge WebView2
Runtime gerekir; Windows 11'de ve güncel Windows 10'da zaten vardır.

Her [GitHub sürümünde](https://github.com/Aseloth99/winmint/releases/latest) bu deponun o sürümünden derlenmiş bir exe de bulunur.
Güncellemelerini resmî sürümle aynı yerden alır.

**Katılımsız kurulum:** aynı exe `WinMint-Katılımsız.exe` adıyla (adında "Katılımsız" ya da "Katilimsiz" geçen her ad olur)
açılınca WinMint'i soru sormadan, yönetici izni istemeden bu kullanıcıya kurar: `%LOCALAPPDATA%\Programs\WinMint`
klasörüne gider, Başlat menüsüne ve masaüstüne kısayol koyar, Ayarlar > Uygulamalar'da görünür ve oradan kaldırılır (ya da
`WinMint.exe --kaldir`, sessizi için `--sessiz`). Başka her adla taşınabilir uygulama olarak çalışır.

## Bilmekte yarar var

- Yedek, hesaplarıyla birlikte bütün bir Windows'tur. Başkasının ulaşamayacağı bir yerde saklayın. Başkasına Windows vermek için
  yedek yerine **Temiz Kurulum**'u kullanın: kendi Windows'unuzun kopyası, kişisel veriler çıkarılsa bile hesabınızı taşır.
- Yedeği, gerekmeden önce deneyin: ISO'yu yapın, boştaki bir bilgisayarı ya da sanal makineyi onunla başlatın, çalıştığını görün.
- Windows lisansı bilgisayara aittir. WinMint Windows'u taşır, etkinleştirmez.
- Ayarlar `%APPDATA%\WinMint` klasöründedir. Yardımcı, geri alınacakların listesini `%ProgramData%\WinMint` içinde tutar.

### Klavye kısayolları

| Tuşlar | Ne yapar |
|---|---|
| `Ctrl+1` … `Ctrl+8` | Yukarıdan aşağıya sayfalar |
| `Ctrl+,` | Ayarlar |
| `Ctrl+Q` | Çıkış (pencereyi kapatmak yalnızca gizler) |

## Güncellemeler ve duyurular

WinMint dört saatte bir `https://macik.com.tr/api/updates/check` adresine yeni sürüm olup olmadığını sorar (Ayarlar →
Güncellemeler'den kapatabilir ya da orada **Güncellemeleri Denetle**'ye basabilirsiniz). İstekte yalnızca uygulamanın adı ve sürümü
vardır.

- İndirme adresi `https` olmalı ve `macik.com.tr`'ye ait olmalıdır; dosya bu işlemciye uygun bir Windows programı olmalı ve
  sunucunun verdiği SHA-256 değerini tutmalıdır.
- Çalışan exe yerinde değiştirilir ve uygulama yeniden başlar. Yeni sürüm iki kez açılamazsa önceki geri gelir ve o sürüm bir daha
  önerilmez.
- Güncelleme, siz istemedikçe süren bir işi bölmez.

Sunucu bir duyuru da gönderebilir: pencerenin üstünde tek satır düz yazı; kapatınca bir daha gelmez.

## Komut satırı (betikler ve yapay zekâ için)

`WinMint.exe --cli <komut> [seçenekler]` pencere açmadan çalışır. stdout'taki her satır bir JSON nesnesidir: ilerleme satırları
`{"event":"progress",...}` ve en sonda tek bir sonuç, `{"ok":true,...}` ya da
`{"ok":false,"error":{"code":"...","message":"..."}}`. Çıkış kodları: `0` başarılı, `1` iş başarısız, `2` yanlış komut, seçenek ya da
değer.

| Komut | Ne yapar |
| --- | --- |
| `info` | Bilgisayar: Windows, diskler, kapalı olanlar |
| `disks` | Diskler ve üzerlerindekiler |
| `backups` | Bu bilgisayardaki WinMint yedekleri |
| `backup --folder F --file N` | Yedek alır (`--add`, `--disc`, `--leave-out`, `--fast` …) |
| `clean-iso --iso I --folder F --file N` | Microsoft'unkinden temiz kurulum ISO'su |
| `care <iş>` | Bakım işlerinden biri |
| `help [komut]` | Bütün komutlar, seçenekler ve örnekler, JSON olarak |

Yönetici izni isteyen komutlar bunu söyler (`needs_admin`); onları yönetici olarak açılmış bir konsoldan başlatın.

## Kaynaktan derleme

Gerekenler: Windows 10 ya da 11, [Rust](https://rustup.rs) (sürümü `rust-toolchain.toml` belirler; Windows'taki her Rust programı
gibi Visual Studio'nun C++ derleme araçlarını ister) ve [Node.js](https://nodejs.org) 22 ya da üstü.

```powershell
git clone https://github.com/Aseloth99/winmint.git
cd winmint
npm ci
npm run build
cargo build --release -p wm-setup
cargo build --release -p winmint --features custom-protocol
```

Diskteki kurulum ekranı (`wm-setup`) önce derlenir: uygulamanın içine girer. Program `target\release\winmint.exe` olur. Yalnız
`npm run dev`, arayüzü örnek verilerle tarayıcıda açar.

Testler:

```powershell
cargo test --workspace
npm run check
npm test
```

| Klasör | İçinde ne var |
|---|---|
| `crates/wm-core` | İşin kendisi: anlık kopya, imaj, disk, önyükleme, kayıt defteri, ISO, USB, temiz kurulum, bakım, yardımcı |
| `crates/wm-setup` | Diskteki kurulum ekranı; kendini çizer, Windows'un küçük kurtarma sisteminden başka bir şey istemez |
| `src-tauri` | Uygulama: pencere, tepsi, bildirimler, işler, güncellemeler, komut satırı |
| `src` | Arayüz (Svelte 5) |

## Lisans

[MIT](LICENSE)
