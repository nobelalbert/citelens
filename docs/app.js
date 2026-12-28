'use strict';

(function () {
  const THEME_STORAGE_KEY = 'citelens-theme';
  const GITHUB_LATEST_RELEASE_URL =
    'https://api.github.com/repos/nobelalbert/citelens/releases/latest';
  const RELEASE_FETCH_TIMEOUT_MS = 4500;
  const TOAST_DURATION_MS = 2400;

  const MOCK_SEARCH_DEMOS = {
    assembly: {
      query: 'definisi kerja assembly dan jenis-jenis nya',
      focus: 'Focus: kerja, assembly \u2022 Manufacturing / Machining',
      results: [
        {
          pills: [
            { text: 'OpenAlex', variant: '' },
            { text: '96% Credibility', variant: 'cred' },
            { text: 'Legal OA', variant: 'oa' },
          ],
          title:
            'Product complexity and design of inspection strategies for assembly manufacturing processes',
          venue:
            'International Journal of Production Research \u2022 2023 \u2022 142 citations \u2022 Peer-Reviewed',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Assembly work (kerja assembly) is the structured manufacturing operation of joining fabricated parts into finished sub-assemblies or products; principal types include fixed-position, manual/semi-automated line, U-line cellular, and flexible automated assembly.',
        },
        {
          pills: [
            { text: 'Crossref', variant: '' },
            { text: '92% Credibility', variant: 'cred' },
            { text: 'Open Access', variant: 'oa' },
          ],
          title:
            'Keseimbangan Lintasan Tipe U-Line Assembly pada Perakitan Pompa Air',
          venue:
            'Jurnal Teknik Industri \u2022 2022 \u2022 38 citations \u2022 DOI: 10.22219/jti.v23i2.19482',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Proses perakitan (assembly) menggabungkan komponen terpisah menjadi satu unit produk jadi melalui lintasan lurus (straight-line), lintasan berbentuk U (U-line), serta perakitan modular sesuai aliran stasiun kerja dan waktu siklus.',
        },
      ],
    },
    ppc: {
      query: 'Apa definisi dari ppc.',
      focus: 'Focus: ppc \u2022 Production Planning & Control',
      results: [
        {
          pills: [
            { text: 'OpenAlex', variant: '' },
            { text: '98% Credibility', variant: 'cred' },
            { text: 'Legal Green OA', variant: 'oa' },
          ],
          title:
            'A survey of simulation modeling techniques in production planning and control (PPC)',
          venue:
            'Journal of Manufacturing Systems \u2022 2023 \u2022 284 citations \u2022 Peer-Reviewed',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Production Planning and Control (PPC) is the systematic management function that coordinates demand forecasting, capacity and material scheduling (MPS/MRP), shop-floor routing, and progress tracking to deliver quality output on schedule at minimal cost.',
        },
        {
          pills: [
            { text: 'Crossref', variant: '' },
            { text: '91% Credibility', variant: 'cred' },
            { text: 'Open Access', variant: 'oa' },
          ],
          title:
            'Perencanaan dan Pengendalian Produksi (PPC) pada Industri Manufaktur',
          venue:
            'Jurnal Rekayasa Sistem Industri \u2022 2022 \u2022 64 citations \u2022 DOI: 10.26593/jrsi.v11i1.5412',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Production Planning and Control (PPC) didefinisikan sebagai proses perencanaan, penjadwalan, pengoordinasian, dan pengendalian seluruh sumber daya produksi\u2014bahan baku, mesin, dan tenaga kerja\u2014agar target produksi tercapai secara efisien.',
        },
      ],
    },
    fasting: {
      query: 'How does intermittent fasting affect insulin sensitivity?',
      focus: 'Focus: intermittent, fasting, insulin, sensitivity',
      results: [
        {
          pills: [
            { text: 'Europe PMC', variant: '' },
            { text: '97% Credibility', variant: 'cred' },
            { text: 'Legal Green OA', variant: 'oa' },
          ],
          title:
            'Intermittent fasting interventions for treatment of overweight and obesity in adults',
          venue:
            'JBI Database of Systematic Reviews \u2022 2021 \u2022 419 citations \u2022 Legal Green OA',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Across clinical trials, intermittent fasting reduced fasting insulin concentrations by 11%\u201332% and significantly improved HOMA-IR insulin sensitivity in overweight and obese adults.',
        },
        {
          pills: [
            { text: 'Crossref', variant: '' },
            { text: '99% Credibility', variant: 'cred' },
            { text: 'Unpaywall OA', variant: 'oa' },
          ],
          title:
            'Effects of Time-Restricted Eating on Insulin Sensitivity',
          venue:
            'New England Journal of Medicine (NEJM) \u2022 2022 \u2022 712 citations \u2022 Peer-Reviewed',
          highlightLabel: 'Auto-Highlighted Answer',
          highlightText:
            'Early time-restricted feeding enhanced pancreatic beta-cell responsiveness and lowered postprandial insulin excursions, yielding measurable improvements in peripheral insulin sensitivity within five weeks.',
        },
      ],
    },
  };

  const BRUSH_LABELS = {
    answer: 'Answer',
    finding: 'Key Finding',
    method: 'Methodology',
    caveat: 'Caveat / Limit',
  };

  let toastTimer = null;

  function getSavedTheme() {
    try {
      const stored = window.localStorage.getItem(THEME_STORAGE_KEY);
      if (stored === 'light' || stored === 'dark') {
        return stored;
      }
    } catch (_) {
      // Ignore storage access errors in restricted contexts.
    }
    return 'dark';
  }

  function saveTheme(theme) {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch (_) {
      // Ignore storage write errors in restricted contexts.
    }
  }

  function updateThemeToggleButton(button, theme) {
    if (!button) return;
    const nextLabel = theme === 'dark' ? 'Light' : 'Dark';
    button.setAttribute(
      'aria-label',
      theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'
    );
    button.setAttribute('aria-pressed', theme === 'light' ? 'true' : 'false');

    const explicitLabel = button.querySelector(
      '[data-theme-label], .theme-label, .theme-toggle-label'
    );
    if (explicitLabel) {
      explicitLabel.textContent = nextLabel;
      return;
    }

    if (button.children.length === 0) {
      button.textContent = nextLabel;
      return;
    }

    for (let i = 0; i < button.childNodes.length; i += 1) {
      const node = button.childNodes[i];
      if (node.nodeType === Node.TEXT_NODE && node.nodeValue.trim().length > 0) {
        const leadingSpace = /^\s/.test(node.nodeValue) ? ' ' : '';
        node.nodeValue = leadingSpace + nextLabel;
        return;
      }
    }

    const lastChild = button.lastElementChild;
    if (
      lastChild &&
      lastChild.tagName === 'SPAN' &&
      lastChild.getAttribute('aria-hidden') !== 'true'
    ) {
      lastChild.textContent = nextLabel;
      return;
    }

    button.textContent = nextLabel;
  }

  function applyTheme(theme) {
    const normalized = theme === 'light' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', normalized);
    updateThemeToggleButton(document.getElementById('theme-toggle'), normalized);
    return normalized;
  }

  function showToast(message) {
    const toast = document.getElementById('toast');
    if (!toast) return;

    toast.textContent = message;
    toast.classList.add('is-visible');

    if (toastTimer !== null) {
      window.clearTimeout(toastTimer);
    }
    toastTimer = window.setTimeout(function () {
      toast.classList.remove('is-visible');
      toastTimer = null;
    }, TOAST_DURATION_MS);
  }

  function fallbackCopyText(text) {
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', '');
    textarea.style.position = 'fixed';
    textarea.style.top = '-9999px';
    textarea.style.left = '-9999px';
    textarea.style.opacity = '0';

    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();

    let copied = false;
    try {
      copied = document.execCommand('copy');
    } catch (_) {
      copied = false;
    }
    document.body.removeChild(textarea);
    return copied;
  }

  async function copyTextToClipboard(text) {
    if (
      navigator.clipboard &&
      typeof navigator.clipboard.writeText === 'function'
    ) {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch (_) {
        // Fall through to legacy textarea copy (e.g., on file:// origins).
      }
    }
    return fallbackCopyText(text);
  }

  function initThemeToggle() {
    let currentTheme = applyTheme(getSavedTheme());
    const toggleBtn = document.getElementById('theme-toggle');
    if (!toggleBtn) return;

    toggleBtn.addEventListener('click', function () {
      currentTheme = currentTheme === 'dark' ? 'light' : 'dark';
      applyTheme(currentTheme);
      saveTheme(currentTheme);
    });
  }

  function initMockTabs() {
    const navButtons = Array.prototype.slice.call(
      document.querySelectorAll('.mock-nav-btn[data-mock-tab]')
    );
    const panels = Array.prototype.slice.call(
      document.querySelectorAll('.mock-panel[data-mock-panel]')
    );
    if (navButtons.length === 0 || panels.length === 0) return;

    const usesHiddenAttr = panels.some(function (panel) {
      return panel.hasAttribute('hidden');
    });

    function activateTab(tabId) {
      navButtons.forEach(function (btn) {
        const isMatch = btn.getAttribute('data-mock-tab') === tabId;
        btn.classList.toggle('is-active', isMatch);
        if (btn.getAttribute('role') === 'tab') {
          btn.setAttribute('aria-selected', isMatch ? 'true' : 'false');
        } else {
          btn.setAttribute('aria-pressed', isMatch ? 'true' : 'false');
        }
      });

      panels.forEach(function (panel) {
        const isMatch = panel.getAttribute('data-mock-panel') === tabId;
        panel.classList.toggle('is-active', isMatch);
        if (usesHiddenAttr) {
          panel.hidden = !isMatch;
        }
      });
    }

    navButtons.forEach(function (btn) {
      btn.addEventListener('click', function () {
        const targetTab = btn.getAttribute('data-mock-tab');
        if (targetTab) {
          activateTab(targetTab);
        }
      });
    });
  }

  function createMockResultCard(item) {
    const card = document.createElement('article');
    card.className = 'mock-card';

    const meta = document.createElement('div');
    meta.className = 'mock-card-meta';

    item.pills.forEach(function (pillData) {
      const pill = document.createElement('span');
      pill.className = 'mock-pill';
      if (pillData.variant === 'oa') {
        pill.classList.add('mock-pill--oa');
      } else if (pillData.variant === 'cred') {
        pill.classList.add('mock-pill--cred');
      }
      pill.textContent = pillData.text;
      meta.appendChild(pill);
    });

    const title = document.createElement('h4');
    title.className = 'mock-card-title';
    title.textContent = item.title;

    const venue = document.createElement('p');
    venue.className = 'mock-card-venue';
    venue.textContent = item.venue;

    const highlightBox = document.createElement('div');
    highlightBox.className = 'mock-highlight-box';

    const highlightLabel = document.createElement('span');
    highlightLabel.className = 'mock-highlight-label';
    highlightLabel.textContent = item.highlightLabel;

    const highlightBody = document.createElement('p');
    highlightBody.textContent = item.highlightText;

    highlightBox.appendChild(highlightLabel);
    highlightBox.appendChild(highlightBody);

    card.appendChild(meta);
    card.appendChild(title);
    card.appendChild(venue);
    card.appendChild(highlightBox);

    return card;
  }

  function initMockSearchDemo() {
    const chips = Array.prototype.slice.call(
      document.querySelectorAll('.mock-query-chip[data-mock-query]')
    );
    const queryInput = document.getElementById('mock-query-input');
    const focusPill = document.getElementById('mock-focus-pill');
    const resultsContainer = document.getElementById('mock-results-container');

    if (chips.length === 0 && !resultsContainer) return;

    function renderQuery(key) {
      const demo = MOCK_SEARCH_DEMOS[key];
      if (!demo) return;

      chips.forEach(function (chip) {
        const isMatch = chip.getAttribute('data-mock-query') === key;
        chip.classList.toggle('is-active', isMatch);
        chip.setAttribute('aria-pressed', isMatch ? 'true' : 'false');
      });

      if (queryInput) {
        if ('value' in queryInput) {
          queryInput.value = demo.query;
        } else {
          queryInput.textContent = demo.query;
        }
      }

      if (focusPill) {
        focusPill.textContent = demo.focus;
      }

      if (resultsContainer) {
        const fragment = document.createDocumentFragment();
        demo.results.forEach(function (item) {
          fragment.appendChild(createMockResultCard(item));
        });
        resultsContainer.replaceChildren(fragment);
      }
    }

    chips.forEach(function (chip) {
      chip.addEventListener('click', function () {
        const key = chip.getAttribute('data-mock-query');
        if (key && Object.prototype.hasOwnProperty.call(MOCK_SEARCH_DEMOS, key)) {
          renderQuery(key);
        }
      });
    });

    if (queryInput && 'value' in queryInput) {
      queryInput.addEventListener('keydown', function (event) {
        if (event.key !== 'Enter') return;
        event.preventDefault();
        const raw = queryInput.value.toLowerCase();
        if (raw.includes('ppc') || raw.includes('production planning')) {
          renderQuery('ppc');
        } else if (raw.includes('fasting') || raw.includes('insulin')) {
          renderQuery('fasting');
        } else {
          renderQuery('assembly');
        }
      });
    }

    if (resultsContainer && resultsContainer.children.length === 0) {
      const activeChip = chips.find(function (chip) {
        return chip.classList.contains('is-active');
      });
      const initialKey =
        (activeChip && activeChip.getAttribute('data-mock-query')) || 'assembly';
      renderQuery(
        Object.prototype.hasOwnProperty.call(MOCK_SEARCH_DEMOS, initialKey)
          ? initialKey
          : 'assembly'
      );
    }
  }

  function initMockReaderBrushDemo() {
    const brushButtons = Array.prototype.slice.call(
      document.querySelectorAll('.mock-brush-btn[data-brush]')
    );
    const selectedPassage = document.getElementById('mock-selected-passage');
    const popoverPreview = document.getElementById('mock-popover-preview');
    const activeBrushLabel = document.querySelector(
      '#mock-active-brush-label, [data-brush-label]'
    );

    function selectBrush(brush) {
      brushButtons.forEach(function (btn) {
        const isMatch = btn.getAttribute('data-brush') === brush;
        btn.classList.toggle('is-active', isMatch);
        btn.setAttribute('aria-pressed', isMatch ? 'true' : 'false');
      });

      if (selectedPassage) {
        selectedPassage.setAttribute('data-active-brush', brush);
      }
      if (popoverPreview) {
        popoverPreview.setAttribute('data-active-brush', brush);
      }
      if (activeBrushLabel && BRUSH_LABELS[brush]) {
        activeBrushLabel.textContent = BRUSH_LABELS[brush];
      }
    }

    brushButtons.forEach(function (btn) {
      btn.addEventListener('click', function () {
        const brush = btn.getAttribute('data-brush');
        if (brush) {
          selectBrush(brush);
        }
      });
    });

    document.addEventListener('click', function (event) {
      const saveBtn =
        event.target && typeof event.target.closest === 'function'
          ? event.target.closest('#mock-save-hl-btn, [data-mock-save-hl]')
          : null;
      if (!saveBtn) return;
      showToast('Saved highlight to Praktikum PPC & Assembly (no duplicates)');
    });
  }

  function initCopyButtons() {
    document.addEventListener('click', function (event) {
      const btn =
        event.target && typeof event.target.closest === 'function'
          ? event.target.closest('.js-copy-btn')
          : null;
      if (!btn) return;

      let textToCopy = '';
      const targetSelector = btn.getAttribute('data-copy-target');
      const directText = btn.getAttribute('data-copy-text');

      if (targetSelector) {
        try {
          const targetEl = document.querySelector(targetSelector);
          if (targetEl) {
            textToCopy = (
              'value' in targetEl && typeof targetEl.value === 'string'
                ? targetEl.value
                : targetEl.textContent || ''
            ).trim();
          }
        } catch (_) {
          // Ignore malformed CSS selector.
        }
      } else if (directText !== null) {
        textToCopy = directText;
      }

      if (!textToCopy) return;

      const customToast =
        btn.getAttribute('data-copy-toast') ||
        btn.getAttribute('data-toast-message') ||
        'Copied to clipboard';

      copyTextToClipboard(textToCopy).then(function (ok) {
        if (!ok) {
          showToast('Copy unavailable \u2014 select and press Ctrl+C');
          return;
        }
        btn.classList.add('is-copied');
        window.setTimeout(function () {
          btn.classList.remove('is-copied');
        }, 1600);
        showToast(customToast);
      });
    });
  }

  function formatBytes(bytes) {
    if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes <= 0) {
      return null;
    }
    const mb = bytes / (1024 * 1024);
    if (mb >= 1) {
      return mb.toFixed(2) + ' MB';
    }
    const kb = bytes / 1024;
    if (kb >= 1) {
      return Math.round(kb) + ' KB';
    }
    return bytes + ' B';
  }

  function updateSizeLabel(element, formattedSize) {
    if (!element || !formattedSize) return;
    const current = element.textContent || '';
    const sizePattern = /~?\d+(?:\.\d+)?\s*(?:B|KB|MB|GB)/i;
    if (sizePattern.test(current)) {
      element.textContent = current.replace(sizePattern, formattedSize);
    } else {
      element.textContent = formattedSize;
    }
  }

  function updateVersionBadge(element, tagName) {
    if (!element || typeof tagName !== 'string' || !tagName.trim()) return;
    const normalizedTag = tagName.trim().startsWith('v')
      ? tagName.trim()
      : 'v' + tagName.trim();
    const current = element.textContent || '';
    const versionPattern = /v\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?/;
    if (versionPattern.test(current)) {
      element.textContent = current.replace(versionPattern, normalizedTag);
    } else {
      element.textContent = normalizedTag;
    }
  }

  function isSafeGitHubDownloadUrl(url) {
    return (
      typeof url === 'string' &&
      url
        .toLowerCase()
        .startsWith('https://github.com/nobelalbert/citelens/releases/download/')
    );
  }

  function extractSha256FromDigest(digest) {
    if (typeof digest !== 'string') return null;
    const trimmed = digest.trim();
    const stripped = trimmed.toLowerCase().startsWith('sha256:')
      ? trimmed.slice(7).trim()
      : trimmed;
    if (/^[a-f0-9]{64}$/i.test(stripped)) {
      return stripped.toLowerCase();
    }
    return null;
  }

  function releaseIndicatesAuthenticodeSigned(releaseBody) {
    if (typeof releaseBody !== 'string' || !releaseBody.trim()) return false;
    const hasAuthenticodePhrase = /\bauthenticode\s+signed\b/i.test(releaseBody);
    if (!hasAuthenticodePhrase) return false;
    const hasNegation =
      /\b(?:not|no|without|pending|unsigned|un-signed)\b[^.\n]{0,32}\bauthenticode\s+signed\b/i.test(
        releaseBody
      );
    return !hasNegation;
  }

  function updateTrustSigningStatus(releaseBody) {
    const badgeEl = document.getElementById('trust-signing-badge');
    const detailEl = document.getElementById('trust-signing-detail');
    if (!badgeEl && !detailEl) return;

    const isAuthenticodeSigned = releaseIndicatesAuthenticodeSigned(releaseBody);

    if (badgeEl) {
      badgeEl.textContent = isAuthenticodeSigned
        ? 'Authenticode Signed + SLSA Attested'
        : 'SLSA Build Provenance Attested (Open-Source CI Build)';
      badgeEl.classList.toggle('is-authenticode-signed', isAuthenticodeSigned);
    }

    if (detailEl) {
      detailEl.textContent = isAuthenticodeSigned
        ? 'Authenticode Signed & SLSA Build Provenance Attested — verified Windows publisher signature plus cryptographic GitHub Actions build attestation.'
        : 'SLSA Build Provenance Attested (Open-Source CI Build) — compiled transparently on GitHub Actions windows-latest and cryptographically linked to this public repository.';
    }
  }

  function setOfflineHashFallback() {
    const exeHashEl = document.getElementById('exe-sha256');
    const zipHashEl = document.getElementById('zip-sha256');
    const fallbackNote = 'See SHA256SUMS.txt in GitHub Release';
    if (exeHashEl && /^Syncing live/i.test(exeHashEl.textContent || '')) {
      exeHashEl.textContent = fallbackNote;
    }
    if (zipHashEl && /^Syncing live/i.test(zipHashEl.textContent || '')) {
      zipHashEl.textContent = fallbackNote;
    }
  }

  function initLiveReleaseUpdater() {
    if (typeof window.fetch !== 'function') {
      setOfflineHashFallback();
      return;
    }

    const controller =
      typeof window.AbortController === 'function'
        ? new window.AbortController()
        : null;
    const timeoutId = controller
      ? window.setTimeout(function () {
          controller.abort();
        }, RELEASE_FETCH_TIMEOUT_MS)
      : null;

    window
      .fetch(GITHUB_LATEST_RELEASE_URL, {
        headers: { Accept: 'application/vnd.github+json' },
        signal: controller ? controller.signal : undefined,
      })
      .then(function (response) {
        if (!response || !response.ok) return null;
        return response.json();
      })
      .then(function (release) {
        if (!release || !Array.isArray(release.assets) || release.assets.length === 0) {
          setOfflineHashFallback();
          return;
        }

        const exeAsset = release.assets.find(function (asset) {
          return (
            asset &&
            typeof asset.name === 'string' &&
            asset.name.toLowerCase().endsWith('.exe') &&
            isSafeGitHubDownloadUrl(asset.browser_download_url)
          );
        });

        const zipAsset = release.assets.find(function (asset) {
          return (
            asset &&
            typeof asset.name === 'string' &&
            asset.name.toLowerCase().endsWith('.zip') &&
            isSafeGitHubDownloadUrl(asset.browser_download_url)
          );
        });

        const sumsAsset = release.assets.find(function (asset) {
          return (
            asset &&
            typeof asset.name === 'string' &&
            asset.name.toLowerCase() === 'sha256sums.txt' &&
            isSafeGitHubDownloadUrl(asset.browser_download_url)
          );
        });

        const verifyScriptAsset = release.assets.find(function (asset) {
          return (
            asset &&
            typeof asset.name === 'string' &&
            asset.name.toLowerCase() === 'verify-download.ps1' &&
            isSafeGitHubDownloadUrl(asset.browser_download_url)
          );
        });

        if (!exeAsset && !zipAsset) {
          setOfflineHashFallback();
          return;
        }

        updateVersionBadge(
          document.getElementById('version-badge'),
          release.tag_name
        );
        updateVersionBadge(
          document.getElementById('download-version-eyebrow'),
          release.tag_name
        );
        document.querySelectorAll('.js-version-text').forEach(function (el) {
          updateVersionBadge(el, release.tag_name);
        });

        updateTrustSigningStatus(release.body);

        if (sumsAsset) {
          document.querySelectorAll('.js-download-sums').forEach(function (link) {
            link.setAttribute('href', sumsAsset.browser_download_url);
          });
        }

        if (verifyScriptAsset) {
          document
            .querySelectorAll('.js-download-verify-script')
            .forEach(function (link) {
              link.setAttribute('href', verifyScriptAsset.browser_download_url);
            });
        }

        if (exeAsset) {
          const exeSize = formatBytes(exeAsset.size);
          const exeName = exeAsset.name || 'CiteLens-Windows-x64.exe';

          document.querySelectorAll('.js-download-exe').forEach(function (link) {
            link.setAttribute('href', exeAsset.browser_download_url);
          });
          updateSizeLabel(document.getElementById('exe-size-label'), exeSize);
          updateSizeLabel(document.getElementById('card-exe-size'), exeSize);

          const exeFilenameEl = document.getElementById('exe-card-filename');
          if (exeFilenameEl) {
            exeFilenameEl.textContent = exeName;
          }

          const exeBtnLabel = document.getElementById('exe-download-btn-label');
          if (exeBtnLabel) {
            exeBtnLabel.textContent = 'Download ' + exeName;
          }

          const ghAttestCmd = document.getElementById('gh-attest-cmd');
          if (ghAttestCmd) {
            ghAttestCmd.textContent =
              'gh attestation verify ' + exeName + ' --repo nobelalbert/citelens';
          }

          const exeSha256 = extractSha256FromDigest(exeAsset.digest);
          if (exeSha256) {
            const exeHashEl = document.getElementById('exe-sha256');
            if (exeHashEl) {
              exeHashEl.textContent = exeSha256;
            }

            const vtLink = document.getElementById('virustotal-link');
            if (vtLink) {
              vtLink.setAttribute(
                'href',
                'https://www.virustotal.com/gui/file/' + exeSha256
              );
            }

            const psVerifyCmd = document.getElementById('ps-verify-cmd');
            if (psVerifyCmd) {
              psVerifyCmd.textContent =
                "(Get-FileHash .\\" +
                exeName +
                " -Algorithm SHA256).Hash -ieq '" +
                exeSha256 +
                "'";
            }
          }
        }

        if (zipAsset) {
          const zipSize = formatBytes(zipAsset.size);
          const zipName = zipAsset.name || 'CiteLens-v1.1.0-Windows-x64.zip';

          document.querySelectorAll('.js-download-zip').forEach(function (link) {
            link.setAttribute('href', zipAsset.browser_download_url);
          });
          updateSizeLabel(document.getElementById('zip-size-label'), zipSize);
          updateSizeLabel(document.getElementById('card-zip-size'), zipSize);

          const zipFilenameEl = document.getElementById('zip-card-filename');
          if (zipFilenameEl) {
            zipFilenameEl.textContent = zipName;
          }

          const zipBtnLabel = document.getElementById('zip-download-btn-label');
          if (zipBtnLabel) {
            zipBtnLabel.textContent = 'Download ' + zipName;
          }

          const zipSha256 = extractSha256FromDigest(zipAsset.digest);
          if (zipSha256) {
            const zipHashEl = document.getElementById('zip-sha256');
            if (zipHashEl) {
              zipHashEl.textContent = zipSha256;
            }
          }
        }

        setOfflineHashFallback();
      })
      .catch(function () {
        // Silently keep hardcoded v1.1.0 defaults when private (404), rate-limited, or offline.
        setOfflineHashFallback();
      })
      .finally(function () {
        if (timeoutId !== null) {
          window.clearTimeout(timeoutId);
        }
      });
  }

  // Apply saved theme immediately to minimize flash before DOMContentLoaded.
  applyTheme(getSavedTheme());

  function init() {
    initThemeToggle();
    initMockTabs();
    initMockSearchDemo();
    initMockReaderBrushDemo();
    initCopyButtons();
    initLiveReleaseUpdater();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
