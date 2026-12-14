(function () {
  const backdrop = document.createElement('div');
  backdrop.id = 'paper-picker';
  backdrop.className = 'paper-picker-backdrop interactive-el';
  backdrop.innerHTML = `
    <div class="paper-picker-sheet" onclick="event.stopPropagation()">
      <svg class="paper-picker-pin" viewBox="0 0 24 44" fill="none" aria-hidden="true">
        <path d="M7 10 V31 C7 35.5 10.5 39 15 39 C19.5 39 22 35.5 22 31 V8 C22 4.2 19 1.5 15.2 1.5 C11.4 1.5 8.5 4.2 8.5 8 V27 C8.5 29.5 10.5 31.5 13 31.5 C15.5 31.5 17.5 29.5 17.5 27 V11"
              stroke="#2563EB" stroke-width="2.6" stroke-linecap="round"/>
      </svg>
      <div class="pp-header">
        <button type="button" class="pp-nav-btn" id="pp-prev">◀</button>
        <span id="pp-month-label"></span>
        <button type="button" class="pp-nav-btn" id="pp-next">▶</button>
      </div>
      <div class="pp-weekdays">
        <span>T2</span><span>T3</span><span>T4</span><span>T5</span><span>T6</span><span>T7</span><span>CN</span>
      </div>
      <div class="pp-days" id="pp-days"></div>
      <div class="pp-time-row">
        <span>⏰ Giờ:</span>
        <input type="number" id="pp-hour" class="pp-time-input" min="0" max="23" />
        <span>:</span>
        <input type="number" id="pp-min" class="pp-time-input" min="0" max="59" />
      </div>
      <div class="pp-presets">
        <button type="button" class="pp-chip" data-preset="today">Hôm nay</button>
        <button type="button" class="pp-chip" data-preset="tomorrow">Ngày mai</button>
        <button type="button" class="pp-chip" data-time="14:00">14:00</button>
        <button type="button" class="pp-chip" data-time="17:00">17:00</button>
        <button type="button" class="pp-chip" data-time="20:00">20:00</button>
      </div>
      <div class="pp-actions">
        <button type="button" class="pp-clear" id="pp-clear">Xóa giờ</button>
        <button type="button" class="pp-done" id="pp-done">Xong ✓</button>
      </div>
    </div>
  `;
  document.body.appendChild(backdrop);

  let viewYear = 2026;
  let viewMonth = 11; // 0-indexed
  let selDate = new Date();
  let onSaveCb = null;

  function pad(n) {
    return String(n).padStart(2, '0');
  }

  function renderCal() {
    const label = document.getElementById('pp-month-label');
    label.textContent = `Tháng ${viewMonth + 1} / ${viewYear}`;
    const daysEl = document.getElementById('pp-days');
    daysEl.innerHTML = '';

    const first = new Date(viewYear, viewMonth, 1);
    const startOffset = (first.getDay() + 6) % 7; // Monday = 0
    const startDate = new Date(viewYear, viewMonth, 1 - startOffset);

    for (let i = 0; i < 42; i++) {
      const d = new Date(startDate.getFullYear(), startDate.getMonth(), startDate.getDate() + i);
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'pp-day';
      if (d.getMonth() !== viewMonth) btn.classList.add('other');
      if (
        d.getFullYear() === selDate.getFullYear() &&
        d.getMonth() === selDate.getMonth() &&
        d.getDate() === selDate.getDate()
      ) {
        btn.classList.add('selected');
      }
      btn.textContent = d.getDate();
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        selDate = new Date(d.getFullYear(), d.getMonth(), d.getDate());
        viewYear = selDate.getFullYear();
        viewMonth = selDate.getMonth();
        renderCal();
      });
      daysEl.appendChild(btn);
    }
  }

  function closePicker() {
    backdrop.classList.remove('open');
    if (window.syncDesktopHitRects) window.syncDesktopHitRects();
  }

  backdrop.addEventListener('click', closePicker);

  document.getElementById('pp-prev').addEventListener('click', (e) => {
    e.stopPropagation();
    viewMonth -= 1;
    if (viewMonth < 0) { viewMonth = 11; viewYear -= 1; }
    renderCal();
  });

  document.getElementById('pp-next').addEventListener('click', (e) => {
    e.stopPropagation();
    viewMonth += 1;
    if (viewMonth > 11) { viewMonth = 0; viewYear += 1; }
    renderCal();
  });

  backdrop.querySelectorAll('.pp-chip').forEach((chip) => {
    chip.addEventListener('click', (e) => {
      e.stopPropagation();
      const p = chip.dataset.preset;
      const t = chip.dataset.time;
      if (p === 'today') {
        selDate = new Date();
        viewYear = selDate.getFullYear();
        viewMonth = selDate.getMonth();
        renderCal();
      } else if (p === 'tomorrow') {
        const now = new Date();
        selDate = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
        viewYear = selDate.getFullYear();
        viewMonth = selDate.getMonth();
        renderCal();
      } else if (t) {
        const [hh, mm] = t.split(':');
        document.getElementById('pp-hour').value = hh;
        document.getElementById('pp-min').value = mm;
      }
    });
  });

  document.getElementById('pp-clear').addEventListener('click', (e) => {
    e.stopPropagation();
    if (onSaveCb) onSaveCb('');
    closePicker();
  });

  document.getElementById('pp-done').addEventListener('click', (e) => {
    e.stopPropagation();
    const hh = Math.max(0, Math.min(23, parseInt(document.getElementById('pp-hour').value || '14', 10)));
    const mm = Math.max(0, Math.min(59, parseInt(document.getElementById('pp-min').value || '0', 10)));
    const iso = `${selDate.getFullYear()}-${pad(selDate.getMonth() + 1)}-${pad(selDate.getDate())}T${pad(hh)}:${pad(mm)}`;
    if (onSaveCb) onSaveCb(iso);
    closePicker();
  });

  window.openPaperPicker = function (currentIso, cb) {
    onSaveCb = cb;
    const defaultSoon = new Date(Date.now() + 5 * 60 * 1000);
    const parsed = currentIso ? new Date(currentIso) : defaultSoon;
    const base = isNaN(parsed.getTime()) ? defaultSoon : parsed;
    selDate = new Date(base.getFullYear(), base.getMonth(), base.getDate());
    viewYear = selDate.getFullYear();
    viewMonth = selDate.getMonth();
    document.getElementById('pp-hour').value = pad(base.getHours());
    document.getElementById('pp-min').value = pad(base.getMinutes());
    renderCal();
    backdrop.classList.add('open');
    if (window.syncDesktopHitRects) window.syncDesktopHitRects();
  };
})();
