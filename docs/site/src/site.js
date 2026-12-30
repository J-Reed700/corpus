(() => {
  const root = document.documentElement;
  const themeBtn = document.querySelector('[data-theme-toggle]');

  const applyTheme = (theme) => {
    root.dataset.theme = theme;
    if (themeBtn) {
      themeBtn.textContent = theme === 'dark' ? 'Light' : 'Dark';
      themeBtn.setAttribute('aria-label', `Switch to ${theme === 'dark' ? 'light' : 'dark'} theme`);
    }
  };

  if (themeBtn) {
    applyTheme(root.dataset.theme || 'light');
    themeBtn.addEventListener('click', () => {
      const next = root.dataset.theme === 'dark' ? 'light' : 'dark';
      try {
        localStorage.setItem('sourcework-site-theme', next);
      } catch {
        // ignore storage restrictions
      }
      applyTheme(next);
    });
  }

  const bindTabs = (tabSelector, panelSelector, tabDataKey, panelDataKey) => {
    const tabs = Array.from(document.querySelectorAll(tabSelector));
    const panels = Array.from(document.querySelectorAll(panelSelector));
    if (!tabs.length || !panels.length) return null;

    const activate = (id) => {
      tabs.forEach((tab) => {
        const active = tab.dataset[tabDataKey] === id;
        tab.setAttribute('aria-selected', active ? 'true' : 'false');
        tab.tabIndex = active ? 0 : -1;
      });
      panels.forEach((panel) => {
        panel.hidden = panel.dataset[panelDataKey] !== id;
      });
    };

    tabs.forEach((tab) => {
      tab.addEventListener('click', () => activate(tab.dataset[tabDataKey]));
      tab.addEventListener('keydown', (event) => {
        if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
        event.preventDefault();
        const idx = tabs.indexOf(tab);
        const nextIdx = (idx + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length;
        tabs[nextIdx].focus();
        activate(tabs[nextIdx].dataset[tabDataKey]);
      });
    });

    return activate;
  };

  const activateOs = bindTabs('[data-os-tab]', '[data-os-panel]', 'osTab', 'osPanel');
  if (activateOs) {
    const ua = navigator.userAgent || '';
    if (/Windows/i.test(ua)) {
      activateOs('windows');
    } else if (/Linux/i.test(ua) && !/Android/i.test(ua)) {
      activateOs('linux');
    } else {
      activateOs('macos');
    }
  }

  bindTabs('[data-shot-tab]', '[data-shot-panel]', 'shotTab', 'shotPanel');

  // Copy buttons for shell snippets
  document.querySelectorAll('[data-copy-text]').forEach((button) => {
    button.addEventListener('click', async () => {
      const text = button.getAttribute('data-copy-text') || '';
      try {
        await navigator.clipboard.writeText(text);
        const prev = button.textContent;
        button.textContent = 'Copied';
        setTimeout(() => {
          button.textContent = prev;
        }, 1400);
      } catch {
        // Clipboard unavailable in insecure context
      }
    });
  });

  // Screenshot lightbox
  const lightbox = document.querySelector('[data-lightbox]');
  if (lightbox) {
    const lbImg = lightbox.querySelector('[data-lightbox-img]');
    const lbCaption = lightbox.querySelector('[data-lightbox-caption]');
    const lbClose = lightbox.querySelector('[data-lightbox-close]');
    let lastTrigger = null;

    const close = () => {
      lightbox.hidden = true;
      document.body.style.overflow = '';
      if (lastTrigger) lastTrigger.focus();
    };

    document.querySelectorAll('[data-zoom-src]').forEach((trigger) => {
      trigger.addEventListener('click', () => {
        lastTrigger = trigger;
        lbImg.src = trigger.getAttribute('data-zoom-src') || '';
        lbImg.alt = trigger.getAttribute('data-zoom-alt') || '';
        lbCaption.textContent = trigger.getAttribute('data-zoom-caption') || '';
        lightbox.hidden = false;
        document.body.style.overflow = 'hidden';
        lbClose.focus();
      });
    });

    lbClose.addEventListener('click', close);
    lightbox.addEventListener('click', (event) => {
      if (event.target === lightbox) close();
    });
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && !lightbox.hidden) close();
    });
  }
})();
