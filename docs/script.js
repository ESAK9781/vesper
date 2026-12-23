/* ==========================================================================
   VESPER — Lightweight Vanilla JS Interactions
   Sticky nav, subtle hero parallax, scroll reveals, live Typography Preview,
   and colophon copy button.
   ========================================================================== */

(function () {
  'use strict';

  /* ------------------------------------------------------------------------
     1. Sticky Header & Mobile Drawer
     ------------------------------------------------------------------------ */
  const header = document.getElementById('site-header');
  const menuToggle = document.getElementById('menu-toggle');
  const mobileMenu = document.getElementById('mobile-menu');

  function syncHeaderState() {
    if (!header) return;
    header.classList.toggle('is-scrolled', window.scrollY > 36);
  }

  window.addEventListener('scroll', syncHeaderState, { passive: true });
  syncHeaderState();

  if (menuToggle && mobileMenu) {
    menuToggle.addEventListener('click', () => {
      const isOpen = !mobileMenu.hidden;
      mobileMenu.hidden = isOpen;
      menuToggle.setAttribute('aria-expanded', String(!isOpen));
    });

    mobileMenu.querySelectorAll('a').forEach((link) => {
      link.addEventListener('click', () => {
        mobileMenu.hidden = true;
        menuToggle.setAttribute('aria-expanded', 'false');
      });
    });
  }

  /* ------------------------------------------------------------------------
     2. Subtle Hero Parallax (respects prefers-reduced-motion)
     ------------------------------------------------------------------------ */
  const heroMedia = document.getElementById('hero-parallax');
  const prefersReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  if (heroMedia && !prefersReducedMotion) {
    let ticking = false;
    window.addEventListener(
      'scroll',
      () => {
        if (ticking) return;
        ticking = true;
        window.requestAnimationFrame(() => {
          const offset = Math.min(window.scrollY, window.innerHeight) * 0.14;
          heroMedia.style.transform = `translate3d(0, ${offset}px, 0)`;
          ticking = false;
        });
      },
      { passive: true }
    );
  }

  /* ------------------------------------------------------------------------
     3. Tasteful Scroll Reveal
     ------------------------------------------------------------------------ */
  const revealNodes = document.querySelectorAll('.reveal');

  if ('IntersectionObserver' in window && !prefersReducedMotion) {
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add('is-visible');
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.12, rootMargin: '0px 0px -40px 0px' }
    );
    revealNodes.forEach((el) => observer.observe(el));
  } else {
    revealNodes.forEach((el) => el.classList.add('is-visible'));
  }

  /* ------------------------------------------------------------------------
     4. Interactive Typography Preview
     ------------------------------------------------------------------------ */
  const PASSAGES = {
    'mark-en': {
      book: 'The Gospel According to Mark',
      edition: 'King James Version · EN',
      chapterTitle: 'Mark IV',
      pericope: 'Jesus Calms the Storm on the Sea of Galilee',
      verses: [
        {
          num: 37,
          segments: [
            { text: 'And there arose a great storm of wind, and the waves beat into the ship, so that it was now full.' },
          ],
        },
        {
          num: 38,
          segments: [
            { text: 'And he was in the hinder part of the ship, asleep on a pillow: and they awake him, and say unto him, Master, carest thou not that we perish?' },
          ],
        },
        {
          num: 39,
          segments: [
            { text: 'And he arose, and rebuked the wind, and said unto the sea, ' },
            { text: 'Peace, be still.', red: true },
            { text: ' And the wind ceased, and there was a great calm.' },
          ],
        },
        {
          num: 40,
          segments: [
            { text: 'And he said unto them, ' },
            { text: 'Why are ye so fearful? how is it that ye have no faith?', red: true },
          ],
        },
        {
          num: 41,
          segments: [
            { text: 'And they feared exceedingly, and said one to another, What manner of man is this, that even the wind and the sea obey him?' },
          ],
        },
      ],
    },
    'john-en': {
      book: 'The Gospel According to John',
      edition: 'King James Version · EN',
      chapterTitle: 'John XIV',
      pericope: 'The Way, the Truth, and the Life',
      verses: [
        {
          num: 1,
          segments: [
            { text: 'Let not your heart be troubled: ye believe in God, believe also in me.', red: true },
          ],
        },
        {
          num: 2,
          segments: [
            { text: 'In my Father’s house are many mansions: if it were not so, I would have told you. I go to prepare a place for you.', red: true },
          ],
        },
        {
          num: 3,
          segments: [
            { text: 'And if I go and prepare a place for you, I will come again, and receive you unto myself; that where I am, there ye may be also.', red: true },
          ],
        },
        {
          num: 6,
          segments: [
            { text: 'Jesus saith unto him, ' },
            { text: 'I am the way, the truth, and the life: no man cometh unto the Father, but by me.', red: true },
          ],
        },
      ],
    },
    'john-la': {
      book: 'Evangelium Secundum Ioannem',
      edition: 'Clementine Vulgate · LA',
      chapterTitle: 'Ioannes I',
      pericope: 'Prologus — In Principio Erat Verbum',
      verses: [
        {
          num: 1,
          segments: [
            { text: 'In principio erat Verbum, et Verbum erat apud Deum, et Deus erat Verbum.' },
          ],
        },
        {
          num: 2,
          segments: [
            { text: 'Hoc erat in principio apud Deum.' },
          ],
        },
        {
          num: 3,
          segments: [
            { text: 'Omnia per ipsum facta sunt: et sine ipso factum est nihil, quod factum est.' },
          ],
        },
        {
          num: 4,
          segments: [
            { text: 'In ipso vita erat, et vita erat lux hominum:' },
          ],
        },
        {
          num: 5,
          segments: [
            { text: 'et lux in tenebris lucet, et tenebrae eam non comprehenderunt.' },
          ],
        },
      ],
    },
  };

  const THEME_LABELS = {
    parchment: 'Parchment',
    sepia: 'Candlelight Sepia',
    ink: 'Deep Ink',
  };

  const LAYOUT_LABELS = {
    manuscript: 'Manuscript',
    paragraph: 'Paragraph',
    verse: 'Verse-by-Verse',
  };

  const workbench = document.getElementById('reader-workbench');
  const folioBook = document.getElementById('folio-book');
  const folioEdition = document.getElementById('folio-edition');
  const chapterTitle = document.getElementById('reader-chapter-title');
  const pericope = document.getElementById('reader-pericope');
  const readerBody = document.getElementById('reader-body');
  const statusSummary = document.getElementById('reader-status-summary');
  const redLetterBtn = document.getElementById('redletter-toggle');

  const state = {
    theme: 'parchment',
    layout: 'manuscript',
    passage: 'mark-en',
    redLetter: true,
  };

  function buildSegmentsFragment(segments, stripFirstChar) {
    const frag = document.createDocumentFragment();
    let stripped = !stripFirstChar;

    segments.forEach((seg) => {
      let text = seg.text;
      if (!stripped && text.length > 0) {
        text = text.slice(1);
        stripped = true;
      }
      if (!text) return;

      if (seg.red) {
        const span = document.createElement('span');
        span.className = 'red-letter';
        span.textContent = text;
        frag.appendChild(span);
      } else {
        frag.appendChild(document.createTextNode(text));
      }
    });

    return frag;
  }

  function renderReader() {
    if (!workbench || !readerBody) return;
    const data = PASSAGES[state.passage];
    if (!data) return;

    workbench.dataset.theme = state.theme;
    workbench.dataset.layout = state.layout;
    workbench.dataset.redletter = String(state.redLetter);

    folioBook.textContent = data.book;
    folioEdition.textContent = data.edition;
    chapterTitle.textContent = data.chapterTitle;
    pericope.textContent = data.pericope;

    readerBody.innerHTML = '';

    if (state.layout === 'manuscript') {
      const wrapper = document.createElement('div');
      wrapper.className = 'manuscript-prose';

      const marginRefs = document.createElement('div');
      marginRefs.className = 'manuscript-margin-refs';
      marginRefs.setAttribute('aria-hidden', 'true');
      data.verses.forEach((v) => {
        const num = document.createElement('span');
        num.textContent = String(v.num);
        marginRefs.appendChild(num);
      });

      const para = document.createElement('p');
      para.className = 'manuscript-paragraph';

      const firstChar = data.verses[0].segments[0].text.charAt(0);
      const dropCap = document.createElement('span');
      dropCap.className = 'manuscript-dropcap';
      dropCap.textContent = firstChar;
      para.appendChild(dropCap);

      data.verses.forEach((v, idx) => {
        if (idx > 0) {
          para.appendChild(document.createTextNode(' '));
        }
        para.appendChild(buildSegmentsFragment(v.segments, idx === 0));
      });

      wrapper.appendChild(marginRefs);
      wrapper.appendChild(para);
      readerBody.appendChild(wrapper);
    } else if (state.layout === 'paragraph') {
      const para = document.createElement('p');
      para.className = 'manuscript-paragraph';

      data.verses.forEach((v, idx) => {
        if (idx > 0) {
          para.appendChild(document.createTextNode(' '));
        }
        const sup = document.createElement('sup');
        sup.className = 'inline-verse-num';
        sup.textContent = String(v.num);
        para.appendChild(sup);
        para.appendChild(buildSegmentsFragment(v.segments, false));
      });

      readerBody.appendChild(para);
    } else {
      const list = document.createElement('div');
      list.className = 'verse-list';

      data.verses.forEach((v) => {
        const row = document.createElement('div');
        row.className = 'verse-row';

        const num = document.createElement('span');
        num.className = 'verse-margin-num';
        num.textContent = String(v.num);

        const text = document.createElement('span');
        text.appendChild(buildSegmentsFragment(v.segments, false));

        row.appendChild(num);
        row.appendChild(text);
        list.appendChild(row);
      });

      readerBody.appendChild(list);
    }

    if (statusSummary) {
      statusSummary.textContent =
        `${LAYOUT_LABELS[state.layout]} · ${THEME_LABELS[state.theme]} · Red Letter ${state.redLetter ? 'On' : 'Off'}`;
    }
  }

  if (workbench) {
    workbench.querySelectorAll('[data-set-theme]').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.theme = btn.dataset.setTheme;
        workbench.querySelectorAll('[data-set-theme]').forEach((b) => b.classList.toggle('is-active', b === btn));
        renderReader();
      });
    });

    workbench.querySelectorAll('[data-set-layout]').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.layout = btn.dataset.setLayout;
        workbench.querySelectorAll('[data-set-layout]').forEach((b) => b.classList.toggle('is-active', b === btn));
        renderReader();
      });
    });

    workbench.querySelectorAll('[data-set-passage]').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.passage = btn.dataset.setPassage;
        workbench.querySelectorAll('[data-set-passage]').forEach((b) => b.classList.toggle('is-active', b === btn));
        renderReader();
      });
    });

    if (redLetterBtn) {
      redLetterBtn.addEventListener('click', () => {
        state.redLetter = !state.redLetter;
        redLetterBtn.classList.toggle('is-active', state.redLetter);
        redLetterBtn.setAttribute('aria-pressed', String(state.redLetter));
        renderReader();
      });
    }

    renderReader();
  }

  /* ------------------------------------------------------------------------
     5. Copy Cargo Command Button
     ------------------------------------------------------------------------ */
  const copyCmdBtn = document.getElementById('copy-cmd-btn');
  if (copyCmdBtn && navigator.clipboard) {
    copyCmdBtn.addEventListener('click', () => {
      navigator.clipboard.writeText('cargo run --release').then(() => {
        const original = copyCmdBtn.textContent;
        copyCmdBtn.textContent = 'Copied';
        window.setTimeout(() => {
          copyCmdBtn.textContent = original;
        }, 1600);
      }).catch(() => {});
    });
  }
})();
