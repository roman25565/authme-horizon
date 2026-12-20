//! The texts in uk/en/ru, generated from the old `data/i18n.tsv` (tab-separated, first row
//! `uk en ru`): a native package only carries `.rs`/`.toml` under `src/`.

pub const TABLE: &str = r##"uk	en	ru
# The messages (core/messages.rs): the configured language writes them, each player reads their own.
Перш ніж почати гру, вам потрібно зареєструвати свій нікнейм! Введіть: /register <пароль> <повторПароля>	Please register to play: /register <password> <confirmPassword>	Чтобы начать игру, зарегистрируйте свой ник! Введите: /register <пароль> <повторПароля>
Для авторизації введіть команду: /login <пароль>	Please log in: /login <password>	Для авторизации введите команду: /login <пароль>
Синтаксис: /register <пароль> <повторПароля>	Usage: /register <password> <confirmPassword>	Использование: /register <пароль> <повторПароля>
Синтаксис: /login <пароль>	Usage: /login <password>	Использование: /login <пароль>
Синтаксис: /changepassword <старийПароль> <новийПароль>	Usage: /changepassword <oldPassword> <newPassword>	Использование: /changepassword <старыйПароль> <новыйПароль>
Синтаксис: /unregister <пароль>	Usage: /unregister <password>	Использование: /unregister <пароль>
Реєстрація пройшла успішно!	Successfully registered!	Регистрация прошла успешно!
Успішна авторизація!	Successful login!	Успешная авторизация!
Ви вийшли зі свого акаунта!	Logged out successfully!	Вы вышли из своего аккаунта!
Пароль успішно змінено!	Password changed successfully!	Пароль успешно изменён!
Дані про реєстрацію успішно видалено.	Successfully unregistered.	Данные о регистрации успешно удалены.
Невірний пароль!	Wrong password!	Неверный пароль!
Невірний пароль! Залишилось спроб: {}	Wrong password! Attempts left: {}	Неверный пароль! Осталось попыток: {}
Паролі не співпадають!	Passwords didn't match!	Пароли не совпадают!
Не можна використовувати свій нікнейм у якості пароля! Будь ласка, виберіть щось інакше...	You can't use your name as password, please choose another one...	Нельзя использовать свой ник в качестве пароля! Пожалуйста, выберите другой...
Цей пароль надто простий! Будь ласка, придумайте інакший...	The chosen password isn't safe, please choose another one...	Этот пароль слишком простой! Пожалуйста, придумайте другой...
Пароль має бути від {} до {} символів.	Your password must be {} to {} characters long.	Пароль должен быть от {} до {} символов.
Пароль не може містити пробілів і службових символів.	Your password can't contain spaces or control characters.	Пароль не может содержать пробелы и служебные символы.
Такий нікнейм вже зареєстровано.	You already have registered this username!	Такой ник уже зарегистрирован.
Цей гравець не є зареєстрованим.	This user isn't registered!	Этот игрок не зарегистрирован.
Ви вже авторизовані!	You're already logged in!	Вы уже авторизованы!
Ви не авторизовані!	You're not logged in!	Вы не авторизованы!
Для використання цієї команди потрібна авторизація.	In order to use this command you must be authenticated!	Для использования этой команды нужна авторизация.
Для доступу до чату потрібна авторизація.	In order to chat you must be authenticated!	Для доступа к чату нужна авторизация.
Час для авторизації сплинув. Будь ласка, спробуйте ще раз!	Login timeout exceeded, you have been kicked from the server, please try again!	Время для авторизации истекло. Пожалуйста, попробуйте ещё раз!
Забагато невірних паролів. Спробуйте ще раз пізніше.	Too many wrong passwords. Try again later.	Слишком много неверных паролей. Попробуйте ещё раз позже.
Зачекайте, попередній запит ще обробляється...	Please wait, your last request is still being processed...	Подождите, предыдущий запрос ещё обрабатывается...
[AuthMe] Помилка. Будь ласка, повідомте адміністратора!	[AuthMe] An unexpected error occurred, please contact an administrator!	[AuthMe] Ошибка. Пожалуйста, сообщите администратору!
Ваш нікнейм містить недопустимі символи! Дозволено: {}	Your username contains illegal characters. Allowed: {}	Ваш ник содержит недопустимые символы! Разрешено: {}
Ваш нікнейм надто короткий або надто довгий! (від {} до {})	Your username is either too short or too long! ({} to {})	Ваш ник слишком короткий или слишком длинный! (от {} до {})
Регістр у вашому нікнеймі відрізняється від регістру при реєстрації. Будь ласка, перезайдіть як {}	You should join using username {}	Регистр букв вашего ника отличается от регистра при регистрации. Пожалуйста, перезайдите как {}
Гравець {} щойно зареєструвався!	{} has just registered!	Игрок {} только что зарегистрировался!
Адміністратор змінив ваш акаунт; будь ласка, авторизуйтесь знову!	An admin changed your account; please log in again!	Администратор изменил ваш аккаунт; пожалуйста, авторизуйтесь снова!
Сесію відновлено: ви авторизовані автоматично (та сама IP-адреса).	Session resumed: logged in automatically (same IP address).	Сессия восстановлена: вы авторизованы автоматически (тот же IP-адрес).
# The glue
Спершу авторизуйтесь: /login <пароль>	Log in first: /login <password>	Сначала авторизуйтесь: /login <пароль>
[AuthMe] ще не готовий	[AuthMe] not ready yet	[AuthMe] ещё не готов
[AuthMe] немає прав	[AuthMe] no permission	[AuthMe] нет прав
# /authme (operators)
Гравця {} зареєстровано.	Registered {}.	Игрок {} зарегистрирован.
Пароль гравця {} змінено.	Changed {}'s password.	Пароль игрока {} изменён.
Недопустимий нікнейм.	Invalid name.	Недопустимый ник.
Гравця {} видалено.	Unregistered {}.	Игрок {} удалён.
{} не в грі.	{} is not online.	{} не в игре.
{} авторизовано.	{} is logged in.	{} авторизован.
{}: останній вхід {}	{}: last login {}	{}: последний вход {}
Акаунтів: {}. Не авторизовані зараз: {}	Accounts: {}. Not logged in now: {}	Аккаунтов: {}. Не авторизованы сейчас: {}
Конфігурації та базу даних було успішно перезавантажено!	Configuration and accounts reloaded.	Конфигурация и база данных успешно перезагружены!
/authme register <гравець> <пароль> — зареєструвати	/authme register <player> <password> — register	/authme register <игрок> <пароль> — зарегистрировать
/authme unregister <гравець> — видалити акаунт	/authme unregister <player> — delete the account	/authme unregister <игрок> — удалить аккаунт
/authme password <гравець> <пароль> — змінити пароль	/authme password <player> <password> — change the password	/authme password <игрок> <пароль> — сменить пароль
/authme forcelogin <гравець> — авторизувати	/authme forcelogin <player> — log them in	/authme forcelogin <игрок> — авторизовать
/authme lastlogin <гравець> — останній вхід	/authme lastlogin <player> — last login	/authme lastlogin <игрок> — последний вход
/authme register <гравець> <пароль>	/authme register <player> <password>	/authme register <игрок> <пароль>
/authme unregister <гравець>	/authme unregister <player>	/authme unregister <игрок>
/authme password <гравець> <пароль>	/authme password <player> <password>	/authme password <игрок> <пароль>
/authme forcelogin <гравець>	/authme forcelogin <player>	/authme forcelogin <игрок>
/authme lastlogin <гравець>	/authme lastlogin <player>	/authme lastlogin <игрок>
# Key + device check (0.4.0).
Вас немає в списку гравців цього сервера. Зверніться до адміністрації.	You are not on this server's player list. Please contact the administration.	Вас нет в списке игроков этого сервера. Обратитесь к администрации.
Нік треба писати так, як його видано:	Write your name exactly as it was issued:	Ник нужно писать так, как он выдан:
Недопустимий нік.	Invalid name.	Недопустимый ник.
Гравець з цим ніком уже на сервері.	A player with this name is already online.	Игрок с этим ником уже на сервере.
Клієнт не надіслав ключ доступу. Встановіть збірку сервера з файлом config/horizon-auth.key і зайдіть знову.	Your client sent no access key. Install the server's modpack with its config/horizon-auth.key file and join again.	Клиент не отправил ключ доступа. Установите сборку сервера с файлом config/horizon-auth.key и зайдите снова.
Невірний ключ доступу. Зверніться до адміністрації.	Wrong access key. Please contact the administration.	Неверный ключ доступа. Обратитесь к администрации.
Цей ключ прив'язаний до іншого пристрою, зверніться до адміністрації	This key is bound to another device, please contact the administration	Этот ключ привязан к другому устройству, обратитесь к администрации
Сюди заходять лише з клієнтом Horizon і збіркою сервера (моди authme і serverkeys). Ванільний клієнт не пускається.	Only the Horizon client with this server's modpack (the authme and serverkeys mods) can join. Vanilla clients are refused.	Сюда заходят только с клиентом Horizon и сборкой сервера (моды authme и serverkeys). Ванильный клиент не пускается.
Цей нік прив'язаний до іншого комп'ютера. Якщо це ваш нік, напишіть адміністрації.	This nick is bound to another computer. If it is yours, write to the admins.	Этот ник привязан к другому компьютеру. Если это ваш ник, напишите администрации.
З цього комп'ютера вже зареєстровано забагато ніків. Зверніться до адміністрації.	Too many nicks are already registered from this computer. Contact the admins.	С этого компьютера уже зарегистрировано слишком много ников. Обратитесь к администрации.
Ваш доступ змінено адміністрацією. Зверніться до адміністрації.	Your access was changed by the administration. Please contact the administration.	Ваш доступ изменён администрацией. Обратитесь к администрации.
Зачекайте: перевіряється ключ доступу...	Please wait: checking your access key...	Подождите: проверяется ключ доступа...
Сервер не може прочитати список гравців. Зверніться до адміністрації.	The server cannot read its player list. Please contact the administration.	Сервер не может прочитать список игроков. Обратитесь к администрации.
"##;
