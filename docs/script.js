/* Vesper website: menu, typography preview, two-language specimen, platform lead. */
(function () {
  'use strict';

  const $ = (id) => document.getElementById(id);
  const el = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const press = (buttons, chosen) =>
    buttons.forEach((b) => b.setAttribute('aria-pressed', String(b === chosen)));

  /* Header and menu ---------------------------------------------------- */
  const header = $('site-header');
  const toggle = $('menu-toggle');
  const menu = $('mobile-menu');
  const setMenu = (open) => {
    menu.hidden = !open;
    toggle.setAttribute('aria-expanded', String(open));
  };
  toggle.addEventListener('click', () => setMenu(menu.hidden));
  menu.addEventListener('click', (e) => { if (e.target.closest('a')) setMenu(false); });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !menu.hidden) { setMenu(false); toggle.focus(); }
  });

  /* The candlelit library drifts slightly slower than the page. */
  const hero = $('hero-parallax');
  const still = window.matchMedia('(prefers-reduced-motion: reduce)');
  let queued = false;
  const onScroll = () => {
    queued = false;
    header.classList.toggle('is-scrolled', window.scrollY > 36);
    const shift = still.matches ? 0 : Math.min(window.scrollY, window.innerHeight) * 0.12;
    hero.style.transform = shift ? `translate3d(0, ${shift}px, 0)` : '';
  };
  window.addEventListener('scroll', () => {
    if (!queued) { queued = true; requestAnimationFrame(onScroll); }
  }, { passive: true });
  onScroll();

  /* Typography preview --------------------------------------------------
     Follows src/ui/reader.rs: four verses to a paragraph (three in the
     Psalms), a three-word lead-in in capitals after the initial, and red
     letter only where a whole paragraph is spoken by Christ. */
  const PASSAGES = {
    'psalm-en': {
      lang: 'en', book: 'Psalms', number: 23, roman: 'XXIII', group: 3,
      edition: 'King James Version (1769) · English',
      verses: [
        'The LORD is my shepherd; I shall not want.',
        'He maketh me to lie down in green pastures: he leadeth me beside the still waters.',
        'He restoreth my soul: he leadeth me in the paths of righteousness for his name’s sake.',
        'Yea, though I walk through the valley of the shadow of death, I will fear no evil: for thou art with me; thy rod and thy staff they comfort me.',
        'Thou preparest a table before me in the presence of mine enemies: thou anointest my head with oil; my cup runneth over.',
        'Surely goodness and mercy shall follow me all the days of my life: and I will dwell in the house of the LORD for ever.',
      ],
    },
    'john-en': {
      lang: 'en', book: 'John', number: 14, roman: 'XIV', group: 4, red: true,
      edition: 'King James Version (1769) · English',
      verses: [
        'Let not your heart be troubled: ye believe in God, believe also in me.',
        'In my Father’s house are many mansions: if it were not so, I would have told you. I go to prepare a place for you.',
        'And if I go and prepare a place for you, I will come again, and receive you unto myself; that where I am, there ye may be also.',
        'And whither I go ye know, and the way ye know.',
      ],
    },
    'john-la': {
      lang: 'la', book: 'Iohannem', number: 1, roman: 'I', group: 4,
      edition: 'Clementine Vulgate (1598) · Latina',
      verses: [
        'In principio erat Verbum, et Verbum erat apud Deum, et Deus erat Verbum.',
        'Hoc erat in principio apud Deum.',
        'Omnia per ipsum facta sunt: et sine ipso factum est nihil, quod factum est.',
        'In ipso vita erat, et vita erat lux hominum:',
      ],
    },
    'romans-de': {
      lang: 'de', book: 'Römer', number: 8, roman: 'VIII', group: 4,
      edition: 'Lutherbibel 1912 · Deutsch',
      verses: [
        'So ist nun nichts Verdammliches an denen, die in Christo Jesu sind, die nicht nach dem Fleisch wandeln, sondern nach dem Geist.',
        'Denn das Gesetz des Geistes, der da lebendig macht in Christo Jesu, hat mich frei gemacht von dem Gesetz der Sünde und des Todes.',
        'Denn was dem Gesetz unmöglich war (sintemal es durch das Fleisch geschwächt ward), das tat Gott und sandte seinen Sohn in der Gestalt des sündlichen Fleisches und der Sünde halben und verdammte die Sünde im Fleisch,',
        'auf daß die Gerechtigkeit, vom Gesetz erfordert, in uns erfüllt würde, die wir nun nicht nach dem Fleische wandeln, sondern nach dem Geist.',
      ],
    },
  };

  const reader = $('reader');
  const body = $('reader-body');
  const redToggle = $('redletter-toggle');
  const state = { passage: 'psalm-en', style: 'illuminated', theme: 'parchment', red: true };

  /** The app's initial, with the opening word kept whole for screen readers. */
  function withInitial(text) {
    const letter = text[0].toUpperCase();
    const words = text.split(' ');
    const lead = words.slice(1, 3).join(' ');
    const frag = document.createDocumentFragment();
    frag.append(el('span', 'sr-only', words[0]));

    const shown = el('span');
    shown.setAttribute('aria-hidden', 'true');
    const initial = el('span', 'initial');
    initial.dataset.motif = window.VESPER_MOTIFS[letter];
    initial.append(el('b', '', letter));
    shown.append(initial, el('span', 'lead-in', words[0].slice(1)));

    frag.append(shown, ' ', el('span', 'lead-in', lead), ` ${words.slice(3).join(' ')}`);
    return frag;
  }

  function render(announce) {
    const data = PASSAGES[state.passage];
    const red = Boolean(data.red && state.red);
    reader.dataset.theme = state.theme;
    reader.dataset.style = state.style;

    $('masthead-book').textContent = data.book;
    $('masthead-chapter').textContent = `Chapter ${data.roman}`;
    $('masthead-title').textContent = `${data.book} ${data.number}`;
    $('masthead-edition').textContent = data.edition;
    $('redletter-control').hidden = !data.red;
    body.lang = data.lang;
    body.classList.toggle('red', red);
    body.replaceChildren();

    if (state.style === 'verse') {
      data.verses.forEach((text, i) => {
        const line = el('div', 'verse-line');
        line.append(el('span', 'verse-num', String(i + 1)), el('p', '', text));
        body.append(line);
      });
    } else {
      for (let i = 0; i < data.verses.length; i += data.group) {
        const verses = data.verses.slice(i, i + data.group);
        const para = el('div', 'para');
        const p = el('p');
        if (state.style === 'paragraph') {
          verses.forEach((text, j) => p.append(el('sup', '', String(i + j + 1)), ` ${text} `));
        } else {
          const text = verses.join(' ');
          p.append(i === 0 ? withInitial(text) : text);
          if (state.style === 'illuminated') {
            para.append(el('span', 'margin-ref', `${i + 1}–${i + verses.length}`));
          }
        }
        para.append(p);
        body.append(para);
      }
    }
    if (announce) {
      $('reader-status').textContent = `${data.book} ${data.number}, ${state.style} layout, ${state.theme} theme`;
    }
  }

  reader.querySelectorAll('[data-set]').forEach((button) => {
    button.addEventListener('click', () => {
      state[button.dataset.set] = button.dataset.value;
      press(reader.querySelectorAll(`[data-set="${button.dataset.set}"]`), button);
      render(true);
    });
  });
  redToggle.addEventListener('click', () => {
    state.red = !state.red;
    redToggle.setAttribute('aria-pressed', String(state.red));
    render(false);
  });
  render(false);

  /* Two languages ------------------------------------------------------- */
  const parallel = $('parallel');
  const modes = parallel.querySelectorAll('.mode-list button');
  const pairs = [...parallel.querySelectorAll('.pairs li')].map((li) => {
    const latin = li.querySelector('[lang="la"]');
    return { li, latin, text: latin.textContent };
  });

  function setMode(button) {
    const mode = button.dataset.mode;
    parallel.dataset.mode = mode;
    press(modes, button);
    pairs.forEach(({ li, latin, text }, i) => {
      li.classList.toggle('is-open', mode === 'tap' && i === 0);
      if (mode !== 'tap') { latin.textContent = text; return; }
      const verse = el('button', '', text);
      verse.type = 'button';
      verse.setAttribute('aria-expanded', String(i === 0));
      verse.addEventListener('click', () => {
        verse.setAttribute('aria-expanded', String(li.classList.toggle('is-open')));
      });
      latin.replaceChildren(verse);
    });
  }
  modes.forEach((button) => button.addEventListener('click', () => setMode(button)));

  /* Lead with the visitor's platform; every option stays on the page. ---- */
  const ua = navigator.userAgent;
  const isIPad = /Macintosh/.test(ua) && navigator.maxTouchPoints > 1;
  const platform = /iPhone|iPad|iPod/.test(ua) || isIPad ? 'ios'
    : /Android/.test(ua) ? 'android'
    : /Macintosh/.test(ua) ? 'mac'
    : /Windows/.test(ua) ? 'windows'
    : /Linux/.test(ua) && !/CrOS/.test(ua) ? 'linux'
    : 'web';
  const LABELS = { ios: 'For this device', android: 'For this device', mac: 'For this Mac', windows: 'For this PC', linux: 'For this computer', web: 'For this computer' };

  const card = document.querySelector(`[data-platform="${platform}"]`);
  card.classList.add('is-yours');
  card.querySelector('h3').before(el('span', 'yours', LABELS[platform]));
  $('platforms').prepend(card);

  // Point the download buttons straight at the right file.
  const file = platform === 'ios' || platform === 'android' ? null
    : card.querySelector('a[href*="/releases/latest/download/"]');
  if (file) {
    document.querySelectorAll('[data-download]').forEach((link) => {
      link.href = file.href;
      link.textContent = file.textContent;
    });
  }

  if (platform === 'web') {
    $('hero-note').lastElementChild.textContent = 'Other ways to get it';
  } else if (platform === 'mac') {
    $('hero-note').lastElementChild.textContent = 'How to open the Mac app the first time';
  }
})();
