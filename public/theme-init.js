// 在页面渲染前应用上次选择的外观，避免启动时闪屏。
// 逻辑与 src/lib/theme.ts 保持一致，存储键为 learnis.theme。
// 上次窗口开着材质时照样透出来，见 src/theme/useWindowMaterial.ts（learnis.material，「材质 透出多少」）。
(function () {
  var preference = 'system';
  var material = null;
  try {
    var stored = window.localStorage.getItem('learnis.theme');
    if (stored === 'light' || stored === 'dark') {
      preference = stored;
    }
    material = window.localStorage.getItem('learnis.material');
  } catch (error) {
    // 存储不可用时跟随系统
  }
  var dark =
    preference === 'dark' ||
    (preference === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  var root = document.documentElement;
  root.dataset.theme = dark ? 'dark' : 'light';
  if (material !== null) {
    // v0.3.3 只存了透出多少
    var parts = material.split(' ');
    root.dataset.material = parts.length > 1 ? parts[0] : 'mica';
    root.style.setProperty('--material-glass', parts[parts.length - 1]);
  }
})();
