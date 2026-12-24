#!/usr/bin/env python3
"""Builds assets/lang/fa.ron and ar.ron from en.ron and the translations of the game.

The manual texts below and in fa_ar_extra.py win over the texts of fa_ar_all.json, which
carries a Persian and Arabic text for every key of en.ron. A key without a text keeps its
English text, so the two files always have every key and parameter of English. Run from the
repository root:
    python3 tools/assetgen/make_fa_ar_lang.py
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from fa_ar_extra import FIX, GLOSSARY, T2
LANG = ROOT / "assets/lang"
ENTRY = re.compile(r'^\s*"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"\s*,?\s*$')

T = {
    # Common
    "common.back": ("بازگشت", "رجوع"),
    "common.cancel": ("لغو", "إلغاء"),
    "common.close": ("بستن", "إغلاق"),
    "common.off": ("خاموش", "إيقاف"),
    "common.on": ("روشن", "تشغيل"),
    "common.remove": ("حذف", "إزالة"),
    "common.save": ("ذخیره", "حفظ"),
    # Home
    "home.singleplayer": ("بازی تکی", "لاعب واحد"),
    "home.settings": ("تنظیمات", "الإعدادات"),
    "home.quit": ("خروج از بازی", "الخروج من اللعبة"),
    "home.quit_title": ("از بازی خارج می‌شوی؟", "هل تخرج من اللعبة؟"),
    "home.quit_confirm": ("خروج", "خروج"),
    "home.bench": ("میز آزمایشی بازی‌ها", "مختبر الألعاب"),
    "home.friends": ("دوستان", "الأصدقاء"),
    "home.multiplayer": ("بازی چندنفره", "اللعب الجماعي"),
    "home.official": ("سرور رسمی", "الخادم الرسمي"),
    "home.content": ("محتوا و افزونه‌ها", "المحتوى والإضافات"),
    "home.replays": ("بازپخش‌ها", "الإعادات"),
    # Worlds
    "worlds.create": ("ساختن", "إنشاء"),
    "worlds.create_failed": ("ساختن جهان ممکن نشد", "تعذّر إنشاء العالم"),
    "worlds.day": ("روز {day}", "اليوم {day}"),
    "worlds.day_seed": ("روز {day} · دانه {seed}", "اليوم {day} · البذرة {seed}"),
    "worlds.default_name": ("جهان جدید", "عالم جديد"),
    "worlds.delete": ("حذف", "حذف"),
    "worlds.delete_body": ("{size} از ذخیره‌های آن برای همیشه پاک می‌شود.", "سيتم حذف {size} من بياناته نهائيًا."),
    "worlds.delete_failed": ("حذف جهان ممکن نشد", "تعذّر حذف العالم"),
    "worlds.delete_permission": ("اجازهٔ حذف این جهان را نداری", "ليست لديك صلاحية لحذف هذا العالم"),
    "worlds.delete_title": ("«{world}» حذف شود؟", "حذف \"{world}\"؟"),
    "worlds.difficulty": ("سختی", "الصعوبة"),
    "worlds.difficulty.easy": ("آسان", "سهل"),
    "worlds.difficulty.hard": ("سخت", "صعب"),
    "worlds.difficulty.normal": ("معمولی", "عادي"),
    "worlds.difficulty.peaceful": ("آرام", "مسالم"),
    "worlds.empty": ("هنوز جهانی نداری", "لا توجد عوالم بعد"),
    "worlds.empty_hint": ("با «جهان جدید» (Ctrl+N) یکی بساز.", "أنشئ عالمًا بزر «عالم جديد» (Ctrl+N)."),
    "worlds.empty_name": ("یک نام بنویس", "أدخل اسمًا"),
    "worlds.exists": ("جهانی با این نام هست", "يوجد عالم بهذا الاسم"),
    "worlds.field.name": ("نام جهان", "اسم العالم"),
    "worlds.field.plan": ("پروندهٔ نقشهٔ جهان (اختیاری)", "ملف خريطة العالم (اختياري)"),
    "worlds.field.plan_placeholder": ("plan.json در پوشهٔ بازی، یا مسیر کامل", "plan.json في مجلد اللعبة، أو مسار كامل"),
    "worlds.plan_missing": ("پروندهٔ نقشهٔ جهان در این مسیر نیست", "لا يوجد ملف خريطة عالم في هذا المسار"),
    "worlds.field.seed": ("دانه (اختیاری)", "البذرة (اختياري)"),
    "worlds.field.seed_random": ("تصادفی", "عشوائي"),
    "worlds.folder_exists": ("پوشه‌ای با این نام هست", "يوجد مجلد بهذا الاسم"),
    "worlds.game_mode": ("حالت بازی", "نمط اللعب"),
    "worlds.in_use": ("این جهان در حال استفاده است", "هذا العالم قيد الاستخدام"),
    "worlds.invalid_name": ("فقط A-Z، a-z، 0-9، فاصله، _ و - را به کار ببر", "استخدم فقط A-Z وa-z و0-9 والمسافات و_ و-"),
    "worlds.invalid_seed": ("عددی از ۰ تا ۴۲۹۴۹۶۷۲۹۵ بنویس", "أدخل رقمًا من 0 إلى 4294967295"),
    "worlds.mode.creative": ("خلاقانه", "إبداعي"),
    "worlds.mode.survival": ("بقا", "بقاء"),
    "worlds.new": ("جهان جدید", "عالم جديد"),
    "worlds.on_disk": ("{size} روی دیسک", "{size} على القرص"),
    "worlds.play": ("بازی", "لعب"),
    "worlds.played_day": ("{n} روز پیش بازی شد", "لُعب قبل {n} يوم"),
    "worlds.played_days": ("{n} روز پیش بازی شد", "لُعب قبل {n} أيام"),
    "worlds.played_hour": ("{n} ساعت پیش بازی شد", "لُعب قبل {n} ساعة"),
    "worlds.played_hours": ("{n} ساعت پیش بازی شد", "لُعب قبل {n} ساعات"),
    "worlds.played_minute": ("{n} دقیقه پیش بازی شد", "لُعب قبل {n} دقيقة"),
    "worlds.played_minutes": ("{n} دقیقه پیش بازی شد", "لُعب قبل {n} دقائق"),
    "worlds.played_now": ("همین حالا بازی شد", "لُعب للتو"),
    "worlds.rename": ("تغییر نام", "إعادة تسمية"),
    "worlds.rename_failed": ("تغییر نام جهان ممکن نشد", "تعذّرت إعادة تسمية العالم"),
    "worlds.rename_permission": ("اجازهٔ تغییر نام این جهان را نداری", "ليست لديك صلاحية لإعادة تسمية هذا العالم"),
    "worlds.rename_title": ("نام «{world}» عوض شود؟", "إعادة تسمية \"{world}\"؟"),
    "worlds.reserved_name": ("ویندوز این نام را نگه داشته است: نام دیگری انتخاب کن", "يحتفظ Windows بهذا الاسم: اختر اسمًا آخر"),
    "worlds.seed": ("دانه {seed}", "البذرة {seed}"),
    "worlds.title": ("جهان‌ها", "العوالم"),
    "worlds.type.archipelago": ("مجمع‌الجزایر", "أرخبيل"),
    "worlds.type.default": ("معمولی", "افتراضي"),
    "worlds.type.large_biomes": ("زیست‌بوم‌های بزرگ", "محيطات حيوية كبيرة"),
    "worlds.unreadable": ("world.ron خوانده نشد", "تعذّرت قراءة world.ron"),
    "worlds.world_type": ("نوع جهان", "نوع العالم"),
    # New world
    "new_world.title": ("جهان جدید", "عالم جديد"),
    "new_world.create": ("ساختن جهان", "إنشاء العالم"),
    # Pause
    "pause.title": ("منوی بازی", "قائمة اللعبة"),
    "pause.back": ("بازگشت به بازی", "العودة إلى اللعبة"),
    "pause.disconnect": ("قطع اتصال", "قطع الاتصال"),
    "pause.mode.adventure": ("ماجراجویی", "مغامرة"),
    "pause.mode.spectator": ("تماشاگر", "مشاهد"),
    "pause.mode.practice": ("تمرین", "تدريب"),
    "pause.not_saved": ("هنوز ذخیره نشده", "لم يُحفظ بعد"),
    "pause.ping": ("{ms} میلی‌ثانیه", "{ms} مللي ثانية"),
    "pause.save_failed": ("ذخیرهٔ جهان ممکن نشد", "تعذّر حفظ العالم"),
    "pause.save_now": ("ذخیرهٔ الان", "احفظ الآن"),
    "pause.save_quit": ("ذخیره و خروج به عنوان", "احفظ واخرج إلى القائمة"),
    "pause.saved": ("جهان ذخیره شد", "حُفظ العالم"),
    "pause.saved_hours": ("{n} ساعت پیش ذخیره شد", "حُفظ قبل {n} ساعة"),
    "pause.saved_minutes": ("{n} دقیقه پیش ذخیره شد", "حُفظ قبل {n} دقيقة"),
    "pause.saved_now": ("همین حالا ذخیره شد", "حُفظ للتو"),
    "pause.saved_seconds": ("{n} ثانیه پیش ذخیره شد", "حُفظ قبل {n} ثانية"),
    "pause.saving": ("در حال ذخیره...", "جارٍ الحفظ..."),
    "pause.server": ("سرور", "الخادم"),
    # Journal
    "journal.title": ("دفترچه", "المجلة"),
    # Interface and settings
    "interface.language": ("زبان", "اللغة"),
    "interface.ui_scale": ("اندازهٔ رابط", "مقياس الواجهة"),
    "interface.ui_scale.auto": ("خودکار", "تلقائي"),
    "interface.ui_scale.limited": ("به‌خاطر بلندی پنجره تا {scale} محدود شد", "محدود بـ {scale} بسبب ارتفاع النافذة"),
    "interface.fps_counter": ("شمارندهٔ FPS", "عداد الإطارات"),
    "interface.fps.graph": ("نمودار", "مخطط"),
    "interface.fps.number": ("عدد", "رقم"),
    "interface.minimap": ("نقشهٔ کوچک", "الخريطة المصغرة"),
    "interface.hints": ("راهنمای اول", "التلميحات الأولى"),
    "interface.grapple_preview": ("مسیر قلاب", "مسار الخطاف"),
    "interface.developer_mode": ("حالت توسعه‌دهنده", "وضع المطوّر"),
    "interface.developer_mode.note": ("میز آزمایشی بازی‌ها و ابزارهای دیگرِ سازندگان بازی را نشان می‌دهد.", "يعرض مختبر الألعاب وأدوات أخرى لمن يصنعون اللعبة."),
    "interface.claude_in_world": ("کلود در جهان", "Claude في العالم"),
    "settings.title": ("تنظیمات", "الإعدادات"),
    "settings.interface": ("رابط", "الواجهة"),
    "settings.video": ("تصویر", "الفيديو"),
    "settings.audio": ("صدا", "الصوت"),
    "settings.controls": ("کنترل‌ها", "التحكم"),
    "settings.about.credits": ("تشکر و اعتبارها", "الشكر والاعتمادات"),
    "settings.about.version": ("نسخهٔ {version}", "الإصدار {version}"),
    "settings.about.notes": ("تازه‌های {version}", "الجديد في {version}"),
    "settings.about.notes_nightly": ("در {version} چه تغییر کرد", "ما تغيّر في {version}"),
    "settings.about.no_notes": ("یادداشت‌های هر نسخه با انتشار آن می‌آیند: ساخت از منبع ندارد.", "تأتي ملاحظات كل إصدار مع نشره: بناء المصدر لا يحتوي عليها."),
    "settings.tab.about": ("درباره", "حول"),
    "settings.tab.hud": ("نمایشگر", "شريط المعلومات"),
    "settings.hud.show_all": ("نمایش همه", "إظهار الكل"),
    "settings.hud.compact_preset": ("فشرده", "مضغوط"),
    "settings.hud.hearts": ("قلب‌ها", "القلوب"),
    "settings.hud.armour": ("زره", "الدرع"),
    "settings.hud.hunger": ("گرسنگی", "الجوع"),
    "settings.hud.air": ("هوا", "الهواء"),
    "settings.hud.experience": ("تجربه", "الخبرة"),
    "settings.hud.ether": ("اتر", "الأثير"),
    "settings.hud.wings": ("بال‌ها", "الأجنحة"),
    "settings.hud.ice_axes": ("تبر یخ", "فؤوس الجليد"),
    "settings.hud.rocket_fuel": ("سوخت موشک", "وقود الصاروخ"),
    "settings.hud.jetpack_fuel": ("سوخت جت‌پک", "وقود حقيبة الطيران"),
    "settings.hud.accessory": ("وسیله", "الإكسسوار"),
    "settings.hud.grapple_hint": ("راهنمای قلاب", "تلميح الخطاف"),
    "settings.hud.posture": ("تعادل", "الاتزان"),
    "settings.hud.bottle": ("هوای لباس فضایی", "هواء بدلة الفضاء"),
    # Hint bars
    "hint.Add": ("افزودن", "إضافة"),
    "hint.Add server": ("افزودن سرور", "إضافة خادم"),
    "hint.Back": ("بازگشت", "رجوع"),
    "hint.Back to game": ("بازگشت به بازی", "العودة إلى اللعبة"),
    "hint.Bind": ("اتصال کلید", "تعيين"),
    "hint.Cancel": ("لغو", "إلغاء"),
    "hint.Centre": ("وسط", "توسيط"),
    "hint.Change": ("تغییر", "تغيير"),
    "hint.Change key": ("تغییر کلید", "تغيير المفتاح"),
    "hint.Choose": ("انتخاب", "اختيار"),
    "hint.Clear": ("پاک کردن", "مسح"),
    "hint.Close": ("بستن", "إغلاق"),
    "hint.Create": ("ساختن", "إنشاء"),
    "hint.Delete": ("حذف", "حذف"),
    "hint.Follow a link": ("رفتن به پیوند", "اتباع رابط"),
    "hint.Friends": ("دوستان", "الأصدقاء"),
    "hint.Join": ("پیوستن", "انضمام"),
    "hint.Journal": ("دفترچه", "المجلة"),
    "hint.Mark": ("علامت", "تحديد"),
    "hint.Move": ("جابه‌جایی", "تنقل"),
    "hint.New world": ("جهان جدید", "عالم جديد"),
    "hint.Play": ("بازی", "لعب"),
    "hint.Quit": ("خروج", "خروج"),
    "hint.Refresh": ("تازه‌سازی", "تحديث"),
    "hint.Remove": ("حذف", "إزالة"),
    "hint.Rename": ("تغییر نام", "إعادة تسمية"),
    "hint.Results": ("نتیجه‌ها", "النتائج"),
    "hint.Save": ("ذخیره", "حفظ"),
    "hint.Scroll": ("پیمایش", "تمرير"),
    "hint.Search": ("جستجو", "بحث"),
    "hint.Select": ("انتخاب", "اختيار"),
    "hint.Send": ("فرستادن", "إرسال"),
    "hint.Send a stack": ("فرستادن یک دسته", "إرسال كومة"),
    "hint.Send them all": ("فرستادن همه", "إرسال الكل"),
    "hint.Tabs": ("زبانه‌ها", "التبويبات"),
    "hint.Zoom": ("بزرگ‌نمایی", "تكبير"),
    # Rule panels
    "rulepanel.title": ("پنل قانون", "لوحة القاعدة"),
    "rulepanel.continue": ("ادامه", "متابعة"),
    "rulepanel.submit": ("فرستادن", "إرسال"),
    "rulepanel.ask": ("پاسخ تو", "إجابتك"),
    "rulepanel.choose_block": ("یک بلوک انتخاب کن", "اختر بلوكًا"),
    "rulepanel.search": ("جستجو", "بحث"),
    "rulepanel.no_blocks": ("هیچ بلوکی پیدا نشد.", "لا يوجد بلوك مطابق."),
    # Dummies
    "dummy.title": ("آدمک", "الدمية"),
    "dummy.read_title": ("آدمک (قفل‌شده)", "الدمية (مقفلة)"),
    "dummy.skin": ("پوسته", "المظهر"),
    "dummy.animation": ("انیمیشن", "الحركة"),
    "dummy.text": ("متن", "النص"),
    "dummy.placeholder": ("متنی را که بالای آدمک نشان داده می‌شود بنویس...", "اكتب النص الذي يظهر فوق الدمية..."),
    "dummy.save": ("ذخیره", "حفظ"),
    "dummy.close": ("بستن", "إغلاق"),
    "dummy.locked_note": ("ذخیره و قفل شد. کلیک راست فقط این پنل را نشان می‌دهد؛ کلیک چپ آدمک را می‌شکند.", "حُفظت وقُفلت. الزر الأيمن يعرض هذه اللوحة فقط؛ الزر الأيسر يكسر الدمية."),
    "dummy.empty_text": ("متنی نیست.", "لا يوجد نص."),
    "dummy.spars": ("آدمک تمرین می‌کند: هر ۲٫۵ ثانیه ضربه می‌زند", "تتدرب الدمية: تضرب كل 2.5 ثانية"),
    "dummy.rests": ("آدمک استراحت می‌کند", "تستريح الدمية"),
    "dummy.animation.idle": ("بی‌حرکت", "ساكن"),
    "dummy.animation.wave": ("دست تکان دادن", "تلويح"),
    "dummy.animation.bow": ("تعظیم", "انحناء"),
    "dummy.animation.cheer": ("تشویق", "هتاف"),
    "dummy.animation.dance": ("رقص", "رقص"),
    "dummy.animation.point": ("اشاره", "إشارة"),
    # Actions (settings key bindings)
    "action.backward": ("رفتن به عقب", "التحرك للخلف"),
    "action.forward": ("رفتن به جلو", "التحرك للأمام"),
    "action.left": ("رفتن به چپ", "التحرك لليسار"),
    "action.right": ("رفتن به راست", "التحرك لليمين"),
    "action.jump": ("پرش", "قفز"),
    "action.sprint": ("دویدن", "عدو"),
    "action.pause": ("توقف", "إيقاف مؤقت"),
    "action.inventory": ("کیف", "الحقيبة"),
    "action.chat": ("گفتگو", "الدردشة"),
    "action.map": ("نقشه", "الخريطة"),
    "action.journal": ("دفترچه", "المجلة"),
    "action.fly_up": ("پرواز به بالا", "الطيران للأعلى"),
    "action.fly_down": ("خم شدن / پرواز به پایین", "الانخفاض / الطيران للأسفل"),
    "action.toggle_fly": ("روشن و خاموش کردن پرواز", "تبديل الطيران"),
    "action.zoom": ("بزرگ‌نمایی", "تكبير"),
    "action.fullscreen": ("تمام‌صفحه", "ملء الشاشة"),
    "action.drop": ("انداختن وسیله", "إسقاط العنصر"),
    "action.swap_hands": ("جابه‌جایی دست‌ها", "تبديل اليدين"),
    "action.fps": ("شمارندهٔ FPS", "عداد الإطارات"),
    "action.debug": ("نمایش اشکال‌زدایی", "عرض التصحيح"),
    "action.camera": ("نمای دوربین", "رؤية الكاميرا"),
    "action.map_zoom_in": ("بزرگ‌نمایی نقشه", "تكبير الخريطة"),
    "action.map_zoom_out": ("کوچک‌نمایی نقشه", "تصغير الخريطة"),
    "action.chunk_borders": ("مرز قطعه‌ها", "حدود المقاطع"),
    "action.render_down": ("کم کردن فاصلهٔ دید", "تقليل مدى العرض"),
    "action.render_up": ("زیاد کردن فاصلهٔ دید", "زيادة مدى العرض"),
    "action.reload_chunks": ("بارگذاری دوبارهٔ قطعه‌ها", "إعادة تحميل المقاطع"),
    "action.use_accessory": ("استفاده از وسیله", "استخدام الإكسسوار"),
    # Inventory
    "inventory.title": ("کیف", "الحقيبة"),
    "inventory.sort": ("مرتب‌سازی", "ترتيب"),
    "inventory.sort.hint": ("دسته‌های صندوق باز یا کوله را جمع و مرتب کن", "اجمع ورتب أكوام الصندوق المفتوح أو الحقيبة"),
    "inventory.items": ("{nb} وسیله", "{nb} عنصر"),
    "inventory.one_item": ("۱ وسیله", "عنصر واحد"),
    "inventory.chest": ("صندوق", "صندوق"),
    "inventory.large_chest": ("صندوق بزرگ", "صندوق كبير"),
    "inventory.ender_chest": ("صندوق اندر", "صندوق الإندر"),
    "inventory.crafting_table": ("میز ساخت", "طاولة الصنع"),
    "inventory.pack": ("کوله", "حقيبة الظهر"),
    "inventory.hold": ("انبار", "عنبر"),
    "inventory.slot.hotbar": ("خانهٔ نوار ابزار {n}", "خانة الشريط {n}"),
    "inventory.slot.off_hand": ("دست دیگر", "اليد الأخرى"),
    "inventory.slot.active": ("فعال", "نشط"),
    "inventory.slot.back": ("پشت", "الظهر"),
    "inventory.slot.passive": ("غیرفعال {n}", "سلبي {n}"),
    # Chat
    "chat.label": ("گفتگو", "الدردشة"),
    "chat.send": ("فرستادن", "إرسال"),
    "chat.placeholder": ("پیامی بنویس...", "اكتب رسالة..."),
    "chat.quick.hello": ("سلام!", "مرحبًا!"),
    "chat.quick.thanks": ("ممنون!", "شكرًا!"),
    "chat.quick.follow": ("دنبالم بیا!", "اتبعني!"),
    "chat.quick.ready": ("آماده‌ای؟", "هل أنت مستعد؟"),
    "chat.quick.well_played": ("خوب بازی کردی!", "أحسنت اللعب!"),
    # Errors
    "error.disk_full": ("دیسک پر است", "القرص ممتلئ"),
    "error.no_permission": ("اجازهٔ نوشتن اینجا را نداری", "ليست لديك صلاحية للكتابة هنا"),
    # Items of the first mission and common blocks
    "item.OakPlanks": ("تخته‌های چوب بلوط", "ألواح خشب البلوط"),
    "item.Stone": ("سنگ", "حجر"),
    "item.Cobblestone": ("سنگ‌فرش", "حجر مرصوف"),
    "item.WoodenPickaxe": ("کلنگ چوبی", "فأس خشبي"),
    "item.Grass": ("چمن", "عشب"),
    "item.OakLog": ("تنهٔ بلوط", "جذع بلوط"),
    "item.OakLeaves": ("برگ بلوط", "أوراق البلوط"),
    "item.OakSapling": ("نهال بلوط", "شتلة بلوط"),
    "item.Lantern": ("فانوس", "فانوس"),
    "item.HewnStone": ("سنگ تراشیده", "حجر منحوت"),
    "item.BreakAccessTool": ("ابزار شکستن", "أداة الكسر"),
    "item.PutAccessTool": ("ابزار گذاشتن", "أداة الوضع"),
    "item.Rulebook": ("کتاب قوانین", "كتاب القواعد"),
    "item.Barrier": ("سد", "حاجز"),
    "item.StonePickaxe": ("کلنگ سنگی", "فأس حجري"),
    "item.DiamondPickaxe": ("کلنگ الماسی", "فأس ألماسي"),
    "item.Dirt": ("خاک", "تراب"),
    "item.Sand": ("ماسه", "رمل"),
    "item.Bedrock": ("سنگ پایه", "حجر الأساس"),
    # Noise / misc
    "mob.TrainingDummy": ("آدمک تمرین", "دمية تدريب"),
}
T.update(T2)


def load_all():
    """The Persian and Arabic text of every key, from fa_ar_all.json, then the manual ones."""
    path = Path(__file__).resolve().parent / "fa_ar_all.json"
    texts = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    merged = {}
    for key, pair in texts.items():
        if isinstance(pair, dict) and "fa" in pair and "ar" in pair:
            merged[key] = (pair["fa"], pair["ar"])
    merged.update(T)
    for code, index in (("fa", 0), ("ar", 1)):
        names = GLOSSARY[code]
        for key, pair in list(merged.items()):
            value = pair[index]
            # Wiki links `[[id|text]]` and placeholders keep their identifiers.
            parts = re.split(r"(\[\[.*?\]\])", value)
            for number, part in enumerate(parts):
                if part.startswith("[[") and part.endswith("]]"):
                    continue
                for old_name, new_name in names:
                    part = re.sub(rf"\b{re.escape(old_name)}\b", new_name, part)
                parts[number] = part
            value = "".join(parts)
            merged[key] = (value, pair[1]) if index == 0 else (pair[0], value)
    merged.update(FIX)
    return merged


def params(text: str):
    return sorted(re.findall(r"\{[^}]*\}", text))


def main():
    en = (LANG / "en.ron").read_text(encoding="utf-8")
    entries = {}
    for line in en.splitlines():
        m = ENTRY.match(line)
        if m:
            entries[m.group(1)] = m.group(2)
    texts = load_all()
    missing = [k for k in T if k not in entries]
    if missing:
        raise SystemExit(f"keys not in en.ron: {missing}")
    for key, (fa, ar) in texts.items():
        if key not in entries:
            continue
        want = params(entries[key])
        for code, text in (("fa", fa), ("ar", ar)):
            got = params(text)
            if got != want:
                raise SystemExit(f"{key} ({code}): parameters {got} != {want}")
    for code, index, title in (
        ("fa", 0, "Persian: every key of English, with Persian texts for the game.\n"),
        ("ar", 1, "Arabic: every key of English, with Arabic texts for the game.\n"),
    ):
        out = [f"// {title}{{"]
        translated = 0
        for line in en.splitlines():
            m = ENTRY.match(line)
            if not m:
                continue
            key = m.group(1)
            if key in texts:
                value = json.dumps(texts[key][index], ensure_ascii=False)
                out.append(f'    "{key}": {value},')
                translated += 1
            else:
                out.append(line)
        out.append("}")
        text = "\n".join(out) + "\n"
        (LANG / f"{code}.ron").write_text(text, encoding="utf-8")
        count = sum(1 for _ in re.finditer(r'^\s*"[^"]+"\s*:', text, re.M))
        print(f"Wrote {code}.ron ({count} keys, {translated} translated)")


if __name__ == "__main__":
    main()
