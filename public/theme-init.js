// 在页面渲染前应用上次选择的外观，避免启动时闪屏。
// 逻辑与 src/lib/theme.ts 保持一致，存储键为 learnis.theme。
// 上次开着系统材质（Mica / Acrylic）时照样透出来，见 src/theme/useWindowMaterial.ts（learnis.material）。
(function () {
  var preference = 'system';
  var glass = null;
  try {
    var stored = window.localStorage.getItem('learnis.theme');
    if (stored === 'light' || stored === 'dark') {
      preference = stored;
    }
    glass = window.localStorage.getItem('learnis.material');
  } catch (error) {
    // 存储不可用时跟随系统
  }
  var dark =
    preference === 'dark' ||
    (preference === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  var root = document.documentElement;
  root.dataset.theme = dark ? 'dark' : 'light';
  if (glass !== null) {
    root.dataset.material = '';
    root.style.setProperty('--material-glass', glass);
  }
})();
