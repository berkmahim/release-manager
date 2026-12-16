# Release Manager

Release Manager, Flutter, native iOS, native Android ve React Native projelerinin sürüm ve derleme süreçlerini tek masaüstü uygulamasında toplar. Tauri 2 uygulaması macOS, Linux ve Windows için paketlenir. Proje kayıtları, derleme geçmişi, kontrol listeleri ve yayın notları cihazda saklanır.

## Kullanım

1. **Proje ekle** ile mobil uygulamanın kök klasörünü seçin. Bir monorepo kullanıyorsanız mobil paketin klasörünü seçin.
2. **Genel bakış** ekranında algılanan platformları, sürüm kaynaklarını ve mevcut çıktıları kontrol edin.
3. **Sürüm rehberi** hazırlık ve kod kontrolünden mağaza yayını ve Git etiketine kadar ilerler. Android ve iOS bulunan projelerde 10 adım görünür. Rehber düğmeleri Git durumunu, analizi, testleri ve derlemeyi çalıştırabilir. Sürüm, notlar ve çıktılara gider, Play Console ile App Store Connect’i açar ve macOS’ta Xcode arşivini veya Transporter’ı açabilir.
4. **Sürüm yönetimi** ekranında sürüm ve yapı numarası değişikliklerini önizleyip uygulayın. Flutter projelerinde varsayılan olarak ardından `flutter pub get` çalışır. Sürüm commit’i önizlemesi, commit’e alınacak takip edilen sürüm dosyalarını gösterir. Git etiketi yerel olarak oluşturulur.
5. **Derlemeler** ekranında hedefi ve gerekiyorsa Gradle modülü, varyantı veya Xcode scheme’ini seçin. Çalışan işlemin günlüğünü izleyebilir, işlemi durdurabilir ve geçmişi inceleyebilirsiniz. Xcode arşivini IPA olarak dışa aktarmak için `ExportOptions.plist` seçin.
6. **Sürüm notları** ekranından Türkçe ve İngilizce mağaza metinlerini yönetin. Git geçmişinden taslak oluşturabilir ve düzenlediğiniz notları kopyalayabilirsiniz.

### Otomatik derleme hazırlığı

Flutter projelerinde `flutter pub get` varsayılan olarak çalışır. `flutter clean` seçiliyse bağımlılıklar her zaman yeniden kurulur. Podfile bulunan iOS projelerinde macOS’ta `pod install` seçilebilir. Ayarlar proje bazında saklanır. **Android + iOS** hedefi uygun Flutter veya React Native projelerinde önce Android AAB’yi, sonra iOS paketini veya arşivini oluşturur. **Hızlı komutlar** bölümünde algılanan Flutter, Gradle, Xcode ve npm komutları bulunur.

Sürüm dosyalarının güncellenmesi ve başarıyla tamamlanan analiz, test, paketleme ve sürüm commit’i işlemleri ilgili rehber adımını işaretler. Mağazaya yükleme ve incelemeye gönderme adımlarını mağazada tamamladıktan sonra rehberde işaretleyin.

### Proje desteği

| Proje | Sürüm kaynağı | Yerel derleme |
| --- | --- | --- |
| Flutter | `pubspec.yaml` | Android AAB ve APK, macOS'ta iOS IPA |
| Native iOS | Xcode yapı ayarları veya `Info.plist` | macOS'ta `.xcarchive`, export ayarlarıyla IPA |
| Native Android | Uygulama modülünün Gradle ayarları | Android AAB ve APK |
| React Native | `package.json` ve mevcut native platform ayarları | Android AAB ve APK, macOS'ta Xcode arşivi ve uygun export ayarlarıyla IPA |
| Expo (managed) | Statik `app.json` ve `package.json` | Native klasörler oluşturulduğunda ilgili Android ve iOS hedefleri |

Değişiklik önizlemesi, doğrudan düzenlenebilen sürüm değerlerini gösterir. Değeri script, değişken veya özel bir Gradle yapılandırmasından gelen projelerde sürüm kaynağını proje içinde güncelleyin. Expo EAS yayınları kendi CLI akışı üzerinden yürütülür.

Android hedefleri için JDK ve Android SDK gerekir. Native Android ve React Native projeleri Gradle Wrapper'ı veya sistemdeki Gradle'ı kullanır. Flutter hedefleri Flutter SDK'sını kullanır. iOS dosyaları üç masaüstü sisteminde de incelenebilir. iOS derlemesi ve imzası için macOS, Xcode ve projenizin imzalama ayarları gerekir. React Native derlemelerinde önce projenizin JS ve gerekiyorsa CocoaPods bağımlılıklarını kurun.

## Geliştirme

Node.js 24, npm, güncel kararlı Rust ve işletim sistemine özgü Tauri bağımlılıkları gerekir. [Tauri geliştirme bağımlılıkları](https://v2.tauri.app/start/prerequisites/)

macOS veya Linux'ta `rustup` kurulumundan sonra terminal `cargo` komutunu bulamıyorsa `source "$HOME/.cargo/env"` komutunu çalıştırın.

```sh
npm ci
npm run tauri dev
```

Masaüstü kurulum paketini üretmek için ilgili işletim sisteminde şu komutu çalıştırın.

| Sistem | Komut |
| --- | --- |
| Linux | `npm run tauri build -- --bundles deb,appimage` |
| macOS | `npm run tauri build -- --bundles app,dmg` |
| Windows | `npm run tauri build -- --bundles nsis,msi` |

Yerel paketler `src-tauri/target/release/bundle/` altında oluşur. macOS'ta Apple Silicon ve Intel için tek paket üretmek isterseniz şu komutları kullanın.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
APPLE_SIGNING_IDENTITY=- npm run tauri build -- --target universal-apple-darwin --bundles app,dmg
```

Universal macOS çıktıları `src-tauri/target/universal-apple-darwin/release/bundle/` dizinindedir.

## GitHub Actions ile paketleme

GitHub'da **Actions → Desktop packages → Run workflow** ile paket işini başlatın; paketler çalışmanın **Artifacts** bölümünde toplanır. `v*` ile eşleşen bir etiket gönderdiğinizde iş akışı paketleri üretir ve aynı adla bir **GitHub Release** oluşturup paketleri sürüme ekler. Tamamlanan çalışmanın **Artifacts** bölümünde aşağıdaki paketler yer alır.

| Sistem | Mimari | Paket |
| --- | --- | --- |
| Linux | x64 ve ARM64 | `.deb`, `.AppImage` |
| macOS | Apple Silicon ve Intel (universal) | `.dmg`, arşivlenmiş `.app` |
| Windows | x64 | NSIS `.exe`, `.msi` |

Linux arşivini açınca AppImage'ın çalıştırma izni korunur. Linux kurulumu WebKitGTK 4.1 destekleyen bir dağıtım gerektirir. İş akışı macOS paketini ad-hoc imzalar. Genel dağıtım için macOS Developer ID ve noter onayı, Windows için Authenticode sertifikası yapılandırılabilir. [Tauri paketleme ve imzalama belgeleri](https://v2.tauri.app/distribute/)

## Lisans

MIT Lisansı altında yayınlanır. Ayrıntılar için [LICENSE](LICENSE) dosyasına bakın.
