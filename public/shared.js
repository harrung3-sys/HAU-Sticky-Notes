window.HAU_NOTES_SHARED = (function () {
  const PAPER_COLORS = [
    { name: 'Trắng kem', swatch: '#F5F2EB', filter: 'none' },
    { name: 'Vàng', swatch: '#FEF08A', filter: 'sepia(0.42) saturate(1.65) brightness(1.04)' },
    { name: 'Xanh mint', swatch: '#BBF7D0', filter: 'sepia(0.35) hue-rotate(65deg) saturate(1.35)' },
    { name: 'Hồng phấn', swatch: '#FBCFE8', filter: 'sepia(0.35) hue-rotate(295deg) saturate(1.4)' },
    { name: 'Xanh trời', swatch: '#BAE6FD', filter: 'sepia(0.3) hue-rotate(155deg) saturate(1.45)' },
    { name: 'Tím nhạt', swatch: '#DDD6FE', filter: 'sepia(0.32) hue-rotate(225deg) saturate(1.4)' }
  ];

  const PIN_COLORS = [
    { name: 'Xanh dương', swatch: '#2563EB', filter: 'none' },
    { name: 'Đỏ', swatch: '#DC2626', filter: 'hue-rotate(135deg) saturate(1.25)' },
    { name: 'Vàng cam', swatch: '#D97706', filter: 'hue-rotate(175deg) saturate(1.4) brightness(1.15)' },
    { name: 'Xanh lá', swatch: '#16A34A', filter: 'hue-rotate(255deg) saturate(1.15)' },
    { name: 'Tím', swatch: '#7C3AED', filter: 'hue-rotate(48deg) saturate(1.1)' },
    { name: 'Đen bạc', swatch: '#334155', filter: 'saturate(0) brightness(0.65) contrast(1.2)' }
  ];

  function normalizeNote(n) {
    if (!Array.isArray(n.blocks)) n.blocks = [];
    if (n.blocks.length === 0) {
      if (n.text && n.text.trim().length > 0) {
        n.blocks.push({ id: 'b-txt-' + n.id, kind: 'text', text: n.text, todos: [], images: [] });
      }
      if (Array.isArray(n.todos) && n.todos.length > 0) {
        n.blocks.push({ id: 'b-td-' + n.id, kind: 'todo', text: '', todos: n.todos, images: [] });
      }
      const imgs = Array.isArray(n.images) && n.images.length > 0 ? n.images : (n.image ? [n.image] : []);
      if (imgs.length > 0) {
        n.blocks.push({ id: 'b-img-' + n.id, kind: 'images', text: '', todos: [], images: imgs });
      }
      if (n.blocks.length === 0) {
        n.blocks.push({ id: 'b-txt-' + n.id, kind: 'text', text: '', todos: [], images: [] });
      }
    }
    return n;
  }

  function formatCreatedDate(ts) {
    const d = ts ? new Date(ts) : new Date();
    if (isNaN(d.getTime())) return '';
    const days = ['CN', 'T2', 'T3', 'T4', 'T5', 'T6', 'T7'];
    const thu = days[d.getDay()];
    return `${thu}, ${String(d.getDate()).padStart(2, '0')}/${String(d.getMonth() + 1).padStart(2, '0')}/${d.getFullYear()}`;
  }

  function formatDueLabel(due) {
    if (!due) return '⏰';
    const d = new Date(due);
    if (isNaN(d.getTime())) return due;
    const now = new Date();
    const hh = String(d.getHours()).padStart(2, '0');
    const mm = String(d.getMinutes()).padStart(2, '0');
    const sameDay = d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
    if (sameDay) return `⏰ ${hh}:${mm}`;
    return `${String(d.getDate()).padStart(2, '0')}/${String(d.getMonth() + 1).padStart(2, '0')} ${hh}:${mm}`;
  }

  function isOverdue(due, done) {
    if (!due || done) return false;
    const d = new Date(due);
    return !isNaN(d.getTime()) && d.getTime() < Date.now();
  }

  // Accepts every common image format: png, jpg/jpeg, gif, webp, bmp, avif, svg, ico,
  // plus HEIC/HEIF/TIFF (converted on the PC by the Rust server when the browser can't decode them).
  const IMAGE_EXT_RE = /\.(png|jpe?g|jfif|gif|webp|bmp|avif|svg|ico|heic|heif|hif|tiff?|dng)$/i;
  const IMAGE_ACCEPT = 'image/*,.heic,.heif,.hif,.avif,.tif,.tiff,.bmp,.webp,.jfif,.dng';

  function isImageFile(file) {
    if (!file) return false;
    return (file.type && file.type.startsWith('image/')) || IMAGE_EXT_RE.test(file.name || '');
  }

  function loadImage(src) {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = reject;
      img.src = src;
    });
  }

  async function serverConvert(file) {
    const ext = ((file.name || '').split('.').pop() || 'bin').toLowerCase();
    const res = await fetch('/api/convert-image', {
      method: 'POST',
      headers: { 'x-file-ext': ext, 'content-type': 'application/octet-stream' },
      body: file
    });
    if (!res.ok) throw new Error('convert failed');
    return URL.createObjectURL(await res.blob());
  }

  // Keeps the ORIGINAL aspect ratio; only scales down so the longest side <= maxDim.
  async function compressImageFile(file) {
    let img = null;
    let tmpUrl = URL.createObjectURL(file);
    try {
      img = await loadImage(tmpUrl);
    } catch (_) {
      URL.revokeObjectURL(tmpUrl);
      tmpUrl = null;
      try {
        tmpUrl = await serverConvert(file);
        img = await loadImage(tmpUrl);
      } catch (err) {
        if (tmpUrl) URL.revokeObjectURL(tmpUrl);
        alert('Không đọc được ảnh: ' + (file.name || '') + '\nCannot read this image format.');
        return null;
      }
    }

    const maxDim = 900;
    let w = img.naturalWidth || img.width;
    let h = img.naturalHeight || img.height;
    if (!w || !h) { w = 600; h = 600; }
    if (w > maxDim || h > maxDim) {
      const scale = maxDim / Math.max(w, h);
      w = Math.round(w * scale);
      h = Math.round(h * scale);
    }
    const c = document.createElement('canvas');
    c.width = w; c.height = h;
    c.getContext('2d').drawImage(img, 0, 0, w, h);
    if (tmpUrl) URL.revokeObjectURL(tmpUrl);

    // WebP keeps PNG transparency and is small; fall back to JPEG if unsupported.
    let url = c.toDataURL('image/webp', 0.85);
    if (!url.startsWith('data:image/webp')) url = c.toDataURL('image/jpeg', 0.85);
    return url;
  }

  async function compressImageFiles(files) {
    const list = Array.from(files || []).filter(isImageFile);
    const out = await Promise.all(list.map(compressImageFile));
    return out.filter(Boolean);
  }

  function getSubtreeCount(list, startIdx) {
    if (!Array.isArray(list) || startIdx < 0 || startIdx >= list.length) return 1;
    const baseLevel = (list[startIdx] && list[startIdx].level) || 0;
    let count = 1;
    while (startIdx + count < list.length && ((list[startIdx + count].level || 0) > baseLevel)) {
      count += 1;
    }
    return count;
  }

  function isHiddenByCollapse(list, idx) {
    if (!Array.isArray(list) || idx <= 0 || idx >= list.length) return false;
    let minLevel = (list[idx] && list[idx].level) || 0;
    if (minLevel === 0) return false;
    for (let i = idx - 1; i >= 0; i--) {
      const lvl = (list[i] && list[i].level) || 0;
      if (lvl < minLevel) {
        if (list[i] && list[i].collapsed) return true;
        minLevel = lvl;
        if (minLevel === 0) break;
      }
    }
    return false;
  }

  return {
    PAPER_COLORS,
    PIN_COLORS,
    normalizeNote,
    formatCreatedDate,
    formatDueLabel,
    isOverdue,
    compressImageFile,
    compressImageFiles,
    isImageFile,
    IMAGE_ACCEPT,
    getSubtreeCount,
    isHiddenByCollapse
  };
})();
window.StickyShared = window.HAU_NOTES_SHARED;
