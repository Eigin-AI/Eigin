// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

(async () => {
    const diagrams = Array.from(document.querySelectorAll('pre.mermaid'));
    if (!diagrams.length) return;

    const sources = diagrams.map(diagram => diagram.textContent);
    const styles = getComputedStyle(document.documentElement);
    const token = name => styles.getPropertyValue(name).trim();
    const spacing = size => parseFloat(token(`--spacing-n${size}`));

    function render() {
        mermaid.initialize({
            startOnLoad: false,
            theme: 'base',
            themeVariables: {
                darkMode: document.documentElement.classList.contains('coal'),
                primaryColor: token('--color-surface-standard-elevated'),
                primaryTextColor: token('--diagram-ink'),
                primaryBorderColor: token('--diagram-ink'),
                clusterBkg: token('--color-surface-standard-elevated'),
                clusterBorder: token('--diagram-ink'),
                lineColor: token('--diagram-line'),
                edgeLabelBackground: token('--color-surface-standard-elevated'),
                fontFamily: token('--font-ui'),
            },
            themeCSS: `
                .node rect, .cluster rect { rx: var(--radius-card); }
                .node rect, .node path { stroke-width: 1.6px; }
                .cluster rect { stroke-width: 2px; }
                .nodeLabel b, .cluster-label, .edgeLabel { font-family: var(--font-display); }
                .nodeLabel b { font-size: 17px; text-transform: uppercase; }
                .cluster-label { font-size: 14px; text-transform: uppercase; letter-spacing: var(--letter-spacing-s); }
                .cluster-label .nodeLabel { white-space: nowrap; color: var(--diagram-ink); }
                .cluster-label p, .edgeLabel p { color: var(--diagram-ink); }
                .flowchart-link { stroke-width: 2px; stroke-linecap: round; }
                .edgeLabel p { padding-inline: var(--spacing-n4); background: var(--color-surface-standard-elevated); }
            `,
            flowchart: {
                useMaxWidth: false,
                padding: spacing(12),
                nodeSpacing: spacing(32),
                rankSpacing: spacing(56),
                subGraphTitleMargin: { top: spacing(8), bottom: spacing(8) },
            },
        });
        diagrams.forEach((diagram, index) => {
            diagram.textContent = sources[index];
            delete diagram.dataset.processed;
        });
        return mermaid.run({ nodes: diagrams });
    }

    for (const diagram of diagrams) {
        const toggle = document.createElement('button');
        toggle.className = 'diagram-zoom';
        toggle.textContent = 'Enlarge diagram';
        toggle.addEventListener('click', () => {
            const large = diagram.classList.toggle('enlarged');
            toggle.textContent = large ? 'Fit diagram' : 'Enlarge diagram';
            diagram.scrollLeft = 0;
        });
        diagram.tabIndex = 0;
        diagram.before(toggle);
    }

    // Mermaid measures labels once, so defer its automatic render until fonts settle.
    mermaid.startOnLoad = false;
    await Promise.allSettled([
        document.fonts.load(`300 16px ${token('--font-ui')}`),
        document.fonts.load(`400 16px ${token('--font-ui')}`),
        document.fonts.load(`700 17px ${token('--font-display')}`),
    ]);
    render();
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', render);
})();
