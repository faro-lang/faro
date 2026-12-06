import fs from 'node:fs';
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { remarkFaroSnippets } from './plugins/remark-faro-snippets.mjs';

const faroGrammar = JSON.parse(
  fs.readFileSync(new URL('../editors/grammars/faro.tmLanguage.json', import.meta.url), 'utf8')
);

export default defineConfig({
  site: 'https://faro-lang.github.io',
  base: '/faro',
  outDir: './_site',
  markdown: {
    remarkPlugins: [remarkFaroSnippets],
  },
  integrations: [
    starlight({
      title: 'Faro',
      description:
        'Verified architecture, schema, contract, and flow specification language (.faro) and formal verifier for humans and coding agents.',
      favicon: '/favicon.svg',
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/faro-lang/faro' },
      ],
      logo: {
        light: './src/assets/faro-lockup-horizontal-light.svg',
        dark: './src/assets/faro-lockup-horizontal-dark.svg',
        replacesTitle: true,
      },
      customCss: ['./src/styles/faro.css'],
      expressiveCode: {
        themes: ['github-dark-default', 'github-light-default'],
        shiki: {
          langs: [faroGrammar],
        },
        styleOverrides: {
          borderRadius: '0.6rem',
        },
      },
      sidebar: [
        {
          label: 'Overview',
          items: [
            { label: 'What is Faro?', slug: 'overview' },
            { label: 'How Faro Works', slug: 'overview/architecture' },
            { label: "v0.2.0 Highlights & Roadmap", slug: 'overview/whats-new' },
          ],
        },
        {
          label: 'Tutorials',
          items: [
            { label: 'Write & prove your first spec', slug: 'tutorials/first-spec' },
            { label: 'Model a retrying saga & locks', slug: 'tutorials/payment-saga' },
            { label: 'Use Faro with coding agents', slug: 'tutorials/agent-workflow' },
          ],
        },
        {
          label: '.faro Language Guide',
          items: [
            { label: 'Catalogs, namespaces & visibility', slug: 'language' },
            { label: 'Types, ranges & schemas', slug: 'language/types-and-schemas' },
            { label: 'Components, ports & contracts', slug: 'language/components-and-ports' },
            { label: 'Flows, retries & compensation', slug: 'language/flows-and-compensation' },
            { label: 'Transactions, SQL isolation & stamps', slug: 'language/transactions-and-sql' },
            { label: 'Machines, locks, obligations & invariants', slug: 'language/state-locks-obligations' },
            { label: 'Relaxations & standard libraries', slug: 'language/assumptions-and-libraries' },
          ],
        },
        {
          label: 'Verification & Workflows',
          items: [
            { label: 'Verification engines (E0–E3 & z3)', slug: 'fundamentals/verification-engines' },
            { label: 'Counterexamples & HTML renders', slug: 'fundamentals/counterexamples-and-renders' },
            { label: 'Speculative what-if & proposals', slug: 'fundamentals/what-if-and-proposals' },
            { label: 'Implementation packets & blueprints', slug: 'fundamentals/packets-and-blueprints' },
            { label: 'MCP server setup (faro mcp)', slug: 'fundamentals/mcp-integration' },
          ],
        },
        {
          label: 'Examples',
          items: [
            { label: 'Guided tour of shipped catalogs', slug: 'examples' },
          ],
        },
        {
          label: 'Reference',
          items: [
            { label: 'CLI command reference', slug: 'reference/cli' },
            { label: 'MCP tool schema reference', slug: 'reference/mcp-tools' },
            { label: 'Diagnostics & error codes', slug: 'reference/diagnostics' },
            { label: '.faro syntax cheat sheet', slug: 'reference/syntax-cheatsheet' },
          ],
        },
      ],
    }),
  ],
});
