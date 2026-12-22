/** 在浏览器页面里执行：逐像素比较两张 PNG（base64），拼出「旧 | 新 | 差异」 */
export async function comparePixels(...pngs) {
  const load = async (png) => {
    const image = new Image();
    image.src = `data:image/png;base64,${png}`;
    await image.decode();
    return image;
  };
  const images = await Promise.all(pngs.map(load));
  const width = Math.max(...images.map((image) => image.width));
  const height = Math.max(...images.map((image) => image.height));
  const canvas = Object.assign(document.createElement('canvas'), { width: width * 3, height });
  const context = canvas.getContext('2d', { willReadFrequently: true });
  // 透明的地方（系统材质、悬浮窗周围）垫上颜色，阴影深一点浅一点都看得出
  context.fillStyle = 'rgb(110, 140, 165)';
  context.fillRect(0, 0, canvas.width, height);
  images.forEach((image, i) => context.drawImage(image, i * width, 0));
  const [before, after] = [0, width].map((x) => context.getImageData(x, 0, width, height).data);

  const diff = new ImageData(width, height);
  const box = { left: width, top: height, right: 0, bottom: 0 };
  let [count, max] = [0, 0];
  for (let i = 0; i < after.length; i += 4) {
    let delta = 0;
    for (let c = i; c < i + 4; c++) delta = Math.max(delta, Math.abs(before[c] - after[c]));
    // 没变的地方画成淡淡的原图，变了的标红
    for (let c = 0; c < 3; c++) diff.data[i + c] = delta ? (c ? 0 : 255) : 204 + after[i + c] / 5;
    diff.data[i + 3] = 255;
    if (!delta) continue;
    count++;
    max = Math.max(max, delta);
    const [x, y] = [(i / 4) % width, Math.floor(i / 4 / width)];
    box.left = Math.min(box.left, x);
    box.right = Math.max(box.right, x);
    box.top = Math.min(box.top, y);
    box.bottom = Math.max(box.bottom, y);
  }
  context.putImageData(diff, width * 2, 0);
  // 变的地方可能只有几个像素，圈出来
  Object.assign(context, { strokeStyle: 'red', lineWidth: 2 });
  const [w, h] = [box.right - box.left, box.bottom - box.top];
  context.strokeRect(width * 2 + box.left - 8, box.top - 8, w + 17, h + 17);
  return { count, max, image: canvas.toDataURL().split(',')[1] };
}
