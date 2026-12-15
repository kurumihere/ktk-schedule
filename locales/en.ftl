login-first = Sign in with /login username password
login-again = Session expired. Sign in with /login username password
login-usage = Use /login username password
login-cancelled = Sign-in cancelled. The password message could not be deleted.
login-rejected = Incorrect username or password.
site-down = The college website is unavailable.
too-many-logins = Too many sign-in attempts.
logged-out = Signed out. Your data has been deleted.
private-only = Only available in a private chat with the bot.
foreign-buttons = These buttons only work in the owner's private chat.
stale-message = This message has expired. Use /schedule
request-failed = Could not complete the request.
schedule-failed = Could not load the schedule.
timeout = The website took too long to respond.
date-format = Use a date like 01.09 or 2026-09-01.
notify-off = Morning notifications are off.
group-prompt = Group number:
group-format = Use digits only for the group number.
unknown-command = Unknown command. See /start
no-access = Access denied.
announce-hint = Reply to a message with /announce to broadcast it.
announce-usage = Use /announce text or reply to a message with /announce.
announce-off = Broadcasts are disabled. OWNER_TELEGRAM_ID is missing.
no-recipients = No recipients.
no-files = No files.
files-offline = Files are unavailable while the website is offline.
files-header = Files
no-pairs-this-week = No classes this week.
stale-schedule = Website unavailable. Showing a saved copy.
inline-login = Sign in to the bot

help =
    /start | main menu
    /login username password | sign in
    /schedule | today’s classes
    /schedule tomorrow | another day
    /schedule 05.11 | date
    /language | language
    /logout | sign out and delete data

help-notifications =
    Notifications
    /notify_on 07:30 | receive your schedule at 07:30
    /notify_off | stop morning delivery

    Turn on alerts for changes today and tomorrow separately in notification settings.

language-prompt = Choose a language / Выберите язык
language-saved = Interface language set to English.

cmd-schedule = Schedule, optionally with a date, e.g. /schedule 05.11
cmd-login = Sign in with /login username password
cmd-logout = Sign out and delete data
cmd-start = Main menu
cmd-my-id = My Telegram ID
cmd-stats = Statistics
cmd-announce = Broadcast a message

signed-in = Signed in to group { $group } | { $subgroup }.
teacher-signed-in = Signed in as a teacher.
stats =
    Statistics

    Users
    Total accounts: { $users }
    Morning schedules: { $notify }
    Schedule changes: { $alerts }

    Bot status
    Version: { $version }
    Uptime: { $uptime }
    Cached sessions: { $sessions }
    Default delivery time: { $time }
announce-done = Delivered: { $sent }, failed: { $failed }.
file-failed = Could not retrieve "{ $name }".

sub-one = Subgroup 1
sub-two = Subgroup 2
sub-common = Whole group
sub-both = Both subgroups
both = Both
inline-title = Group { $group } | { $subgroup }
group-header = Group { $group }

today = Today
today-off = Today is a day off.
day-off = Day off. No classes.
no-classes = No classes.
week = Week { $number } ({ $start } - { $end })
short-week = Week { $number } ({ $start } - { $end })
prev-week = ⬅️ Week
next-week = Week ➡️
refresh = Refresh
my-schedule = My schedule
my-group = My group
other-group = Another group
group-schedule = Group schedule
download = Download files ({ $files })
back = Back
current-week = Current week

pair = Class { $pair }
gap = Free period | Class { $pair }
gap-range = Free period | Classes { $first } - { $last }
lesson-theory = Theory
lesson-practice = Practice
lesson-lab = Lab
lesson-lecture = Lecture
lesson-exam = Exam
lesson-credit = Pass/fail test
lesson-graded-credit = Graded test
lesson-seminar = Seminar
lesson-consultation = Consultation
lesson-independent = Independent study
grade = Grade
mark = Attendance
group = Group
online = Online
room = Room
task = Assignment
deadline = Due
webinar = Webinar

file-count =
    { $count ->
        [one] { $count } file
       *[other] { $count } files
    }

minute = min
hour = h
day = d
pair-count =
    { $count ->
        [one] { $count } class
       *[other] { $count } classes
    }
in-progress = Class { $pair } in progress, { $remaining } left
starts-in = Class { $pair } starts in { $time }
next-class = Next class at { $time }
classes-ended = Classes have ended

month-1 = January
month-2 = February
month-3 = March
month-4 = April
month-5 = May
month-6 = June
month-7 = July
month-8 = August
month-9 = September
month-10 = October
month-11 = November
month-12 = December

day-1 = Mon
day-2 = Tue
day-3 = Wed
day-4 = Thu
day-5 = Fri
day-6 = Sat
day-7 = Sun

cmd-help = Command help

welcome = Sign in with your college account to view your schedule.
login-button = Sign in
login-guide = College sign-in
login-details = Send the command as one message in this chat. The bot will delete the message containing your password before signing in.
login-example = /login username password
menu-button = Main menu
language-button = Language
help-button = Help
settings = Settings
tomorrow = Tomorrow
teacher = Teacher
notifications = Notifications
delivery-time = Delivery time | { $time }
choose-hour = Choose the delivery hour
choose-minute = Choose the delivery time
default-time = Use default | { $time }
exact-time = For an exact time, send /notify_on 07:43
notify-saved = Your schedule will arrive at { $time }.
notify-format = Use HH:MM, for example /notify_on 07:30
notify-enabled = ✅ Morning schedule on
notify-disabled = Morning schedule off
alerts-active = ✅ Schedule change alerts on
alerts-on = ✅ Schedule alerts on
alerts-off = Schedule alerts off
alerts-info = Check today’s and tomorrow’s classes every 15 minutes. The first check is silent.
alerts-title = Schedule changes
alerts-before = Before
alerts-after = Now
alerts-none = No class
choose-subgroup = Choose a subgroup
logout-button = Sign out
logout-question = Sign out? The bot will delete the saved session, schedule and settings.
confirm-logout = Sign out and delete data
cancel = Cancel

inline-guide = Share a schedule in any chat using @{ $bot }.
inline-example = For example, @{ $bot } 369 1 tomorrow shows tomorrow's schedule for group 369, subgroup 1.
