login-first = Нужен вход: /login логин пароль
login-again = Сессия истекла. Нужен вход: /login логин пароль
login-usage = Формат: /login логин пароль
login-cancelled = Вход отменён: сообщение с паролем не удалось удалить.
login-rejected = Неверный логин или пароль.
site-down = Сайт недоступен.
too-many-logins = Слишком много попыток входа.
logged-out = Выход выполнен, данные удалены.
private-only = Только в личном чате с ботом.
foreign-buttons = Кнопки только для владельца, в личном чате.
stale-message = Сообщение устарело: /schedule
request-failed = Не удалось выполнить запрос.
schedule-failed = Не удалось получить расписание.
timeout = Сайт не ответил вовремя.
date-format = Формат даты: 01.09 или 2026-09-01.
notify-off = Утренняя рассылка выключена.
group-prompt = Номер группы:
group-format = Номер группы - только цифры.
unknown-command = Неизвестная команда. Список: /start
no-access = Нет доступа.
announce-hint = Рассылка: /announce ответом на сообщение.
announce-usage = Формат: /announce текст, или /announce ответом на сообщение.
announce-off = Рассылка отключена: не задан OWNER_TELEGRAM_ID.
no-recipients = Получателей нет.
no-files = Файлов нет.
files-offline = Файлы недоступны: сайт не отвечает.
files-header = Файлы:
no-pairs-this-week = Пар на неделе нет.
stale-schedule = Сайт недоступен, сохранённая версия.
inline-login = Нужен вход в боте

help =
    /start | главное меню
    /login логин пароль | вход
    /schedule | расписание на сегодня
    /schedule завтра | другой день
    /schedule 05.11 | дата
    /language | язык
    /logout | выход и удаление данных

help-notifications =
    Уведомления
    /notify_on 07:30 | получать расписание в 07:30
    /notify_off | отключить утреннюю отправку

    Изменения на сегодня и завтра можно включить отдельно в настройках уведомлений.

language-prompt = Выберите язык / Choose a language
language-saved = Язык интерфейса - русский.

cmd-schedule = Расписание, можно с датой: /schedule 05.11
cmd-login = Вход: /login логин пароль
cmd-logout = Выход и удаление данных
cmd-start = Главное меню
cmd-my-id = Мой Telegram ID
cmd-stats = Статистика
cmd-announce = Рассылка всем

signed-in = Вход выполнен: группа { $group } | { $subgroup }.
teacher-signed-in = Вход выполнен: преподаватель.
stats =
    Статистика

    Пользователи
    Всего аккаунтов: { $users }
    Утреннее расписание: { $notify }
    Изменения расписания: { $alerts }

    Работа бота
    Версия: { $version }
    Время работы: { $uptime }
    Сессий в кеше: { $sessions }
    Время по умолчанию: { $time }
announce-done = Доставлено: { $sent }, ошибок: { $failed }.
file-failed = Не удалось получить файл "{ $name }".

sub-one = 1 подгруппа
sub-two = 2 подгруппа
sub-common = общая
sub-both = обе подгруппы
both = Обе
inline-title = Группа { $group } | { $subgroup }
group-header = Группа { $group }

today = Сегодня
today-off = Сегодня выходной.
day-off = Пар нет, выходной.
no-classes = Пар нет.
week = Неделя { $number } (с { $start } по { $end })
short-week = Неделя { $number } ({ $start } - { $end })
prev-week = ⬅️ неделя
next-week = неделя ➡️
refresh = Обновить
my-schedule = Своё расписание
my-group = Своя группа
other-group = Другая группа
group-schedule = Расписание группы
download = Скачать файлы ({ $files })
back = Назад
current-week = Текущая неделя

pair = { $pair } пара
gap = Окно | { $pair } пара
gap-range = Окно | пары { $first } - { $last }
lesson-theory = Теория
lesson-practice = Практика
lesson-lab = Лабораторная
lesson-lecture = Лекция
lesson-exam = Экзамен
lesson-credit = Зачёт
lesson-graded-credit = Дифф. зачёт
lesson-seminar = Семинар
lesson-consultation = Консультация
lesson-independent = Самостоятельная работа
grade = Оценка
mark = Отметка
group = Группа
online = Дистанционно
room = Кабинет
task = Задание
deadline = Срок сдачи
webinar = Вебинар

file-count =
    { $count ->
        [one] { $count } файл
        [few] { $count } файла
        [many] { $count } файлов
       *[other] { $count } файла
    }

minute = мин
hour = ч
day = д
pair-count =
    { $count ->
        [one] { $count } пара
        [few] { $count } пары
        [many] { $count } пар
       *[other] { $count } пары
    }
in-progress = Идёт { $pair }-я пара, осталось { $remaining }
starts-in = { $pair }-я пара начнётся через { $time }
next-class = Следующая пара в { $time }
classes-ended = Занятия закончились

month-1 = января
month-2 = февраля
month-3 = марта
month-4 = апреля
month-5 = мая
month-6 = июня
month-7 = июля
month-8 = августа
month-9 = сентября
month-10 = октября
month-11 = ноября
month-12 = декабря

day-1 = Пн
day-2 = Вт
day-3 = Ср
day-4 = Чт
day-5 = Пт
day-6 = Сб
day-7 = Вс

cmd-help = Помощь по командам

welcome = Для доступа к расписанию войдите в аккаунт колледжа.
login-button = Войти
login-guide = Вход в аккаунт колледжа
login-details = Отправьте команду одним сообщением в этом чате. Бот удалит сообщение с паролем перед входом.
login-example = /login логин пароль
menu-button = Главное меню
language-button = Язык
help-button = Помощь
settings = Настройки
tomorrow = Завтра
teacher = Преподаватель
notifications = Уведомления
delivery-time = Время отправки | { $time }
choose-hour = Выберите час отправки
choose-minute = Выберите время отправки
default-time = По умолчанию | { $time }
exact-time = Для точного времени отправьте /notify_on 07:43
notify-saved = Расписание будет приходить в { $time }.
notify-format = Укажите время в формате ЧЧ:ММ, например /notify_on 07:30
notify-enabled = ✅ Утреннее расписание включено
notify-disabled = Утреннее расписание выключено
alerts-active = ✅ Уведомления об изменениях включены
alerts-on = ✅ Уведомлять об изменениях
alerts-off = Уведомлять об изменениях
alerts-info = Проверка изменений на сегодня и завтра каждые 15 минут. Первая проверка проходит без уведомления.
alerts-title = Изменения в расписании
alerts-before = Было
alerts-after = Стало
alerts-none = Нет занятия
choose-subgroup = Выбор подгруппы
logout-button = Выйти из аккаунта
logout-question = Выйти из аккаунта? Бот удалит сохранённую сессию, расписание и настройки.
confirm-logout = Выйти и удалить данные
cancel = Отмена

inline-guide = В любом чате отправьте расписание через @{ $bot }.
inline-example = Например, @{ $bot } 369 1 завтра покажет расписание группы 369 для первой подгруппы на завтра.
