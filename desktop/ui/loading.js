(function () {
  var LOCALES = {
    en: ["en", "Starting the database and the server…"],
    fr: ["fr", "Démarrage de la base de données et du serveur…"],
    de: ["de", "Datenbank und Server werden gestartet…"],
    es: ["es", "Iniciando la base de datos y el servidor…"],
    "es-MX": ["es-MX", "Iniciando la base de datos y el servidor…"],
    it: ["it", "Avvio del database e del server…"],
    pl: ["pl", "Uruchamianie bazy danych i serwera…"],
    "pt-BR": ["pt-BR", "Iniciando o banco de dados e o servidor…"],
    ru: ["ru", "Запуск базы данных и сервера…"],
    ko: ["ko", "데이터베이스와 서버를 시작하는 중…"],
    "zh-Hans": ["zh-Hans", "正在启动数据库和服务器…"],
    "zh-Hant": ["zh-Hant", "正在啟動資料庫與伺服器…"]
  };
  var lang = new URLSearchParams(window.location.search).get("lang");
  var entry = lang && Object.prototype.hasOwnProperty.call(LOCALES, lang) ? LOCALES[lang] : null;
  if (!entry) return;
  document.documentElement.lang = entry[0];
  var status = document.querySelector('p[role="status"]');
  if (status) status.textContent = entry[1];
})();
