import React from "react";
import { BookOpen, CheckCircle2, Flame, Clock, Users, Shield } from "lucide-react";

export const HelpView: React.FC = () => {
  return (
    <div className="flex flex-col gap-5 pb-6 max-w-5xl">
      <section className="glass-panel rounded-3xl p-6">
        <h2 className="text-lg font-bold flex items-center gap-2">
          <BookOpen className="w-5 h-5 text-[var(--accent-emerald)]" />
          راهنمای ساده کار با مفید اسنایپر و توضیح اصطلاحات
        </h2>
        <p className="text-xs text-[var(--text-muted)] mt-1">
          همه بخش‌های ربات با زبان ساده توضیح داده شده تا بدون هیچ ابهامی روی سرور ویندوزی استفاده کنید.
        </p>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4 mt-5 text-xs leading-6">
          <div className="glass-tile rounded-2xl p-4">
            <h3 className="font-bold text-sm flex items-center gap-1.5 mb-2 text-[var(--accent-emerald)]">
              <Users className="w-4 h-4" />
              ۱. اکانت‌ها و ورود
            </h3>
            <ul className="space-y-1.5 text-[var(--text-secondary)]">
              <li>• هر اکانت را با <strong>نام کاربری، رمز عبور و پنل مفید</strong> (ایزی‌تریدر، مفید آنلاین یا همراه پلاس) تعریف کنید.</li>
              <li>• با زدن دکمه <strong>«ورود»</strong>، ربات مستقیم به سامانه مفید وصل شده و توکن ۶ ساعته را رمزنگاری ذخیره می‌کند.</li>
              <li>• کلید <strong>«صف امروز»</strong> یعنی این کاربر در ارسال امروز شرکت کند؛ کلید <strong>«صف فردا»</strong> برای برنامه‌ریزی فرداست.</li>
            </ul>
          </div>

          <div className="glass-tile rounded-2xl p-4">
            <h3 className="font-bold text-sm flex items-center gap-1.5 mb-2 text-[var(--accent-sky)]">
              <CheckCircle2 className="w-4 h-4" />
              ۲. نحوه تنظیم سفارش اختصاصی هر کاربر
            </h3>
            <ul className="space-y-1.5 text-[var(--text-secondary)]">
              <li>• در بالای «میز کار»، نماد را سرچ و انتخاب کنید تا <strong>کف مجاز، سقف مجاز و حداکثر حجم روز</strong> زنده از TSETMC بیاید.</li>
              <li>• جلوی هر کاربری که می‌خواهید، <strong>مبلغ به میلیون تومان</strong> (مثلاً `50`) را بزنید و روی <strong>«ذخیره»</strong> کلیک کنید.</li>
              <li>• ربات خودکار قیمت را روی <strong>سقف مجاز (خرید)</strong> یا <strong>کف مجاز (فروش)</strong> می‌گذارد و تعداد سهم را دقیق محاسبه می‌کند.</li>
              <li>• اگر فیلد مبلغ را <strong>خالی بگذارید</strong> و «ذخیره» بزنید، خودکار <strong>حداکثر تعداد مجاز روز</strong> برای آن کاربر ثبت می‌شود.</li>
            </ul>
          </div>

          <div className="glass-tile rounded-2xl p-4">
            <h3 className="font-bold text-sm flex items-center gap-1.5 mb-2 text-[var(--accent-amber)]">
              <Clock className="w-4 h-4" />
              ۳. توضیح اصطلاحات زمان‌بند و رگبار
            </h3>
            <ul className="space-y-1.5 text-[var(--text-secondary)]">
              <li>• <strong>فاصله رگبار (ms):</strong> فاصله بین موج‌های متوالی ارسال (مثلاً ۱۰۰ میلی‌ثانیه یعنی هر ۰.۱ ثانیه یک موج بدون معطلی برای پاسخ قبلی).</li>
              <li>• <strong>فاصله اکانت‌ها (ms) [قبلاً استگر]:</strong> اگر ۲۰ اکانت دارید و می‌خواهید همگی دقیقاً در یک میلی‌ثانیه شلیک شوند، این عدد را <strong>۰</strong> بگذارید. اگر بخواهید بین اکانت ۱ تا ۲۰ هر کدام مثلاً ۵ میلی‌ثانیه فاصله بیفتد، عدد `5` می‌گذارید.</li>
              <li>• <strong>جبران RTT (ms):</strong> اگر پینگ سرور شما تا مفید ۲۰ میلی‌ثانیه است، با گذاشتن عدد `10` ربات ۱۰ میلی‌ثانیه زودتر درخواست را می‌فرستد تا دقیقاً سر ساعت به هسته معاملات برسد.</li>
              <li>• <strong>اولویت / تصادفی:</strong> در حالت «اولویت» به ترتیب شماره اکانت‌ها، و در حالت «تصادفی» به‌صورت رندوم برای پخش بار شبکه ارسال می‌شود.</li>
            </ul>
          </div>

          <div className="glass-tile rounded-2xl p-4">
            <h3 className="font-bold text-sm flex items-center gap-1.5 mb-2 text-[var(--accent-rose)]">
              <Flame className="w-4 h-4" />
              ۴. گرم‌کن اختصاصی و نکات تست در روز تعطیل
            </h3>
            <ul className="space-y-1.5 text-[var(--text-secondary)]">
              <li>• هر ۳ پنل (ایزی‌تریدر، مفید آنلاین، همراه پلاس) گرم‌کن مجزا دارند. پیش‌فرض روی متد سبک <strong>OPTIONS</strong> مستقیم روی آدرس سفارش است تا هیچ سفارش صوری ثبت نشود و خطای `GET` روی ایزی‌تریدر پیش نیاید.</li>
              <li>• <strong>نرخ پاسخ‌دهی (%) و RTT</strong> در تب «گرم‌کن و امنیت» نشان می‌دهد اتصال سوکت هر پنل چقدر سریع و پایدار است (حتی در روز تعطیل هم می‌توانید دکمه «تست این پنل» را بزنید تا پینگ واقعی سرور کارگزاری را ببینید).</li>
              <li>• <Shield className="w-3.5 h-3.5 inline ml-1" /> برای امنیت روی VPS، از تب «گرم‌کن و امنیت» می‌توانید رمز عبور اختصاصی برای برنامه فعال کنید.</li>
            </ul>
          </div>
        </div>
      </section>
    </div>
  );
};
