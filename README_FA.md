# Mofid Sniper — موتور دسکتاپ سه‌پنله کارگزاری مفید (Rust + Tauri 2)

نرم‌افزار بومی ویندوز با هسته Rust برای اجرای هم‌زمان سفارش‌ها روی هر ۳ پنل کارگزاری مفید (**ایزی‌تریدر**، **مفید آنلاین** و **همراه پلاس**) با رابط کاربری Apple Liquid Glass (فارسی RTL، تم تیره و روشن).

## معماری ورک‌اسپیس Rust

```text
mofid-rust-sniper/
├── Cargo.toml
├── PROJECT_BRIEF.md          # سند قراردادی و فنی پروژه
├── GUIDE_CLIENT_FA.md        # راهنمای کاربری قدم‌به‌قدم برای معامله‌گر
├── README_FA.md              # همین سند (معماری و راهنمای بیلد)
├── crates/
│   ├── mofid-core/           # مدل‌های دامنه، رمزنگاری AES-256-GCM، سانسور Bearer، پارس دقیق پاسخ سرور
│   ├── mofid-storage/        # دیتابیس واحد SQLite (WAL) برای اکانت‌ها، صف روزانه، توکن‌های رمزنگاری‌شده و لاگ‌ها
│   ├── mofid-adapters/       # استخرهای ایزوله HTTP Keep-Alive (Orbis مجزا از ApiGateway)، گرم‌کن غیرسفارشی، رتبه صف و لغو
│   └── mofid-scheduler/      # ساعت NTP (RFC 4330/5905)، تایمر ۱ms ویندوز (winmm)، حلقه Monotonic و جبران RTT
└── apps/
    └── mofid-desktop/        # نرم‌افزار بومی Tauri 2 (src-tauri + React 19 + Tailwind CSS v4 + فونت آفلاین Vazirmatn)
```

## رفع کامل ۶ ایراد کدهای پایتون قبلی

| # | ایراد قبلی | راه‌حل پیاده‌سازی‌شده در نسخه Rust |
|---|---|---|
| ۱ | ذخیره متن خام رمز/توکن و نشت `Bearer` در فایل دیباگ | رمزنگاری AES-256-GCM داخل SQLite + سانسور خودکار `redact_secrets` در تمام لاگ‌ها و خطاها |
| ۲ | باگ موفقیت کاذب روی HTTP 200 | بررسی صریح فیلدهای `isSuccessful`، `errors`، `errorCode` و `orderId` در `mofid-core::parser` |
| ۳ | انقضای اشتباه توکن (`42600s` به‌جای ۶ ساعت) | شمارش دقیق `MOFID_TOKEN_TTL_SECS = 21_600` (۶ ساعت) با هشدار ۳۰ دقیقه قبل از انقضا |
| ۴ | تداخل فایل مشترک JSON و `taskkill chromedriver.exe` | سرویس واحد Rust با SQLite در حالت WAL و تفکیک کامل هر اکانت × پنل |
| ۵ | ساخت نشست تازه و گرم‌کن ترتیبی کند | دو استخر دائمی مجزا (`orbis_client` و `gateway_client`) با HTTP Keep-Alive + گرم‌کن موازی غیرسفارشی (`HEAD`/`GET`/`OPTIONS`) |
| ۶ | اشباع CPU با ۶۴ ترد busy-wait و نبود NTP | تایمر `timeBeginPeriod(1)` ویندوز + `tokio::time::sleep` + چرخش کوتاه Monotonic فقط در ۳ms پایانی + همگام‌سازی NTP |

## پروتکل‌های ایزوله ۳ پنل مفید

- **ایزی‌تریدر (`EasyTrader`):** میزبان مستقل `https://api-mts.orbis.easytrader.ir` (`Origin: https://d.easytrader.ir`) — ثبت سفارش `/core/api/v2/order`، لغو `/core/api/v2/delete-order`، رتبه صف `/ms/api/MarketSheet/order-place?actionType=get`.
- **مفید آنلاین (`MofidOnline`):** درگاه `https://mofidonline.com/apigateway/api/v1` با `x-appname: titan`، `Origin: https://tg.mofidonline.com` و `"orderFrom": "Titan"`.
- **همراه پلاس (`HamrahPlus`):** درگاه `https://mofidonline.com/apigateway/api/v1` با `x-appname: atlas`، `Origin: https://mobile.mofidonline.com` و مقدار `"orderFrom"` قابل تنظیم (`Atlas` یا `Titan`) بدون تداخل هدر و توکن با مفید آنلاین.

## راهنمای بیلد از سورس (Windows)

پیش‌نیازها برای بیلد از سورس (فقط در محیط توسعه؛ سرور VPS فقط فایل اجرایی نهایی را نیاز دارد):
- Rust (`rustup` / `cargo` نسخه `1.85+` با هدف `x86_64-pc-windows-msvc`)
- Node.js `20+`
- WebView2 Runtime (به‌صورت پیش‌فرض روی Windows 10/11 و Windows Server جدید نصب است)

```powershell
# ۱. تست واحد هسته Rust
cargo test -p mofid-core -p mofid-storage -p mofid-adapters -p mofid-scheduler

# ۲. بیلد رابط کاربری
cd apps\mofid-desktop
npm install
npm run build

# ۳. بیلد نسخه نهایی باینری ویندوز (Release با Embed کامل رابط کاربری)
cd ..\..
cargo build --release -p mofid-desktop --features custom-protocol
# خروجی: target\release\mofid-sniper.exe (+ WebView2Loader.dll)

# ۴. (اختیاری) ساخت نصاب ویندوز (NSIS Setup)
cd apps\mofid-desktop
npx tauri build
```
