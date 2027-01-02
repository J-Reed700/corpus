import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { createReadStream, cpSync, mkdirSync, statSync } from 'node:fs'
import path from 'path'
import type { Plugin } from 'vite'

const excalidrawAssets = path.resolve(
  import.meta.dirname,
  'node_modules/@excalidraw/excalidraw/dist/prod',
)

/**
 * Excalidraw's runtime font loader expects its stylesheet and `fonts/` tree to
 * keep their original relative paths. Serve those assets in development and
 * copy them beside every production renderer build so the local-first editor
 * never falls back to its public CDN. The editor injects this stylesheet only
 * when Canvas opens, avoiding a second Vite-hashed copy of the font family.
 */
function packagedExcalidrawFonts(): Plugin {
  return {
    name: 'sourcework-packaged-excalidraw-fonts',
    configureServer(server) {
      server.middlewares.use('/excalidraw-assets', (request, response, next) => {
        let relativePath: string
        try {
          relativePath = decodeURIComponent(request.url?.split('?')[0] ?? '').replace(/^\/+/, '')
        } catch {
          response.statusCode = 400
          response.end('Invalid font path')
          return
        }

        const filePath = path.resolve(excalidrawAssets, relativePath)
        const supportedAsset = relativePath === 'index.css'
          || (relativePath.startsWith(`fonts${path.sep}`) && relativePath.endsWith('.woff2'))
          || (relativePath.startsWith('fonts/') && relativePath.endsWith('.woff2'))
        if (!supportedAsset || !filePath.startsWith(`${excalidrawAssets}${path.sep}`)) {
          response.statusCode = 403
          response.end('Invalid font path')
          return
        }

        try {
          if (!statSync(filePath).isFile()) {
            next()
            return
          }
          response.setHeader('Content-Type', relativePath === 'index.css' ? 'text/css; charset=utf-8' : 'font/woff2')
          response.setHeader('Cache-Control', 'public, max-age=31536000, immutable')
          createReadStream(filePath).pipe(response)
        } catch {
          next()
        }
      })
    },
    writeBundle(outputOptions) {
      const outputDirectory = path.resolve(outputOptions.dir ?? 'dist')
      const destination = path.join(outputDirectory, 'excalidraw-assets')
      mkdirSync(destination, { recursive: true })
      cpSync(path.join(excalidrawAssets, 'index.css'), path.join(destination, 'index.css'))
      cpSync(path.join(excalidrawAssets, 'fonts'), path.join(destination, 'fonts'), {
        recursive: true,
      })
    },
  }
}

// The copy react-pdf uses, which the `pdfjs-dist` alias below names too.
const pdfjsPackage = path.resolve(import.meta.dirname, 'node_modules/react-pdf/node_modules/pdfjs-dist')
const pdfjsFolders = ['cmaps', 'standard_fonts', 'wasm', 'iccs']

/**
 * PDF.js loads these as a document needs them: character maps for Chinese,
 * Japanese and Korean text, the standard fonts a file may leave out, and the
 * JPEG 2000 and colour profile decoders. Without them those pages come out
 * blank or garbled.
 */
function packagedPdfAssets(): Plugin {
  return {
    name: 'sourcework-packaged-pdf-assets',
    configureServer(server) {
      server.middlewares.use('/pdfjs', (request, response, next) => {
        const [folder, file, ...rest] = (request.url?.split('?')[0] ?? '').replace(/^\/+/, '').split('/')
        if (!pdfjsFolders.includes(folder) || !file || rest.length > 0 || !/^[\w.-]+$/.test(file)) {
          next()
          return
        }
        const filePath = path.join(pdfjsPackage, folder, file)
        try {
          if (!statSync(filePath).isFile()) {
            next()
            return
          }
        } catch {
          next()
          return
        }
        const contentType = file.endsWith('.js')
          ? 'text/javascript'
          : file.endsWith('.wasm') ? 'application/wasm' : 'application/octet-stream'
        response.setHeader('Content-Type', contentType)
        createReadStream(filePath).pipe(response)
      })
    },
    writeBundle(outputOptions) {
      const destination = path.join(path.resolve(outputOptions.dir ?? 'dist'), 'pdfjs')
      for (const folder of pdfjsFolders) {
        cpSync(path.join(pdfjsPackage, folder), path.join(destination, folder), { recursive: true })
      }
    },
  }
}

export default defineConfig({
  plugins: [react(), packagedExcalidrawFonts(), packagedPdfAssets()],
  worker: {
    format: 'es',
  },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: true,
    watch: {
      ignored: [
        '**/.claude/**',
        '**/.worktrees/**',
        '**/.tmp-pr/**',
        '**/crates/**',
        '**/docs/**',
        '**/evals/**',
        '**/e2e-results/**',
        '**/target/**',
      ],
    },
    hmr: {
      protocol: 'ws',
      host: 'localhost',
      port: 5173
    }
  },
  envPrefix: ['VITE_', 'TAURI_'],
  resolve: {
    alias: {
      '@': path.resolve(import.meta.dirname, './src'),
      // Keep PDF.js API + worker on the exact same package instance/version.
      // react-pdf currently depends on its own pdfjs-dist copy.
      'pdfjs-dist': pdfjsPackage,
    },
  },
  build: {
    target: 'esnext',
    manifest: true,
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      treeshake: {
        // A feature's entry files only pass names on (src/tests/lint/featureEntryFiles.test.ts
        // holds them to it). Unless the bundler is told so, importing one name from
        // such a file at startup also loads every other module it names.
        moduleSideEffects: [
          { test: /\/src\/features\/[^/]+\/(index|shell|pages|viewers)\.ts$/, sideEffects: false },
        ],
      },
      output: {
        // Vite 8 uses Rolldown, whose `manualChunks` accepts a function.
        // Keep heavyweight libraries isolated and every emitted JS chunk
        // below the 500 kB warning threshold.
        manualChunks(id) {
          const marker = '/node_modules/';
          const markerIndex = id.lastIndexOf(marker);
          if (markerIndex === -1) return undefined;

          const modulePath = id.slice(markerIndex + marker.length);
          const parts = modulePath.split('/');
          const packageName = modulePath.startsWith('@')
            ? `${parts[0]}/${parts[1]}`
            : parts[0];

          if (['react', 'react-dom', 'zustand'].includes(packageName)) return 'react-vendor';
          if (packageName === '@tanstack/react-query') return 'query-vendor';
          if (packageName === 'react-router') return 'router-vendor';
          // PDF.js (lazy viewers only) and framer-motion (also the side rail) stay
          // unassigned: Rolldown can hoist shared runtime dependencies into a
          // shared manual chunk and load it on cold boot.
          if (packageName === '@tiptap/pm' || packageName.startsWith('prosemirror-')) return 'tiptap-pm';
          if (packageName.startsWith('@tiptap/extension-') || packageName === 'tiptap-markdown') {
            return 'tiptap-extensions';
          }
          if (packageName === '@tiptap/react') return 'tiptap-react';
          if (packageName.startsWith('@tiptap/')) return 'tiptap-core';
          if (packageName === 'lowlight' || packageName === 'highlight.js') return 'syntax-languages';
          if (packageName === 'mammoth') return 'docx-renderer';
          if (packageName === 'dompurify') return 'sanitizer';
          // lucide-react, date-fns and cmdk stay unassigned: grouped, every icon
          // and helper any lazy page uses was loaded at startup. Unassigned,
          // each lands beside the pages that import it.
          if (packageName.startsWith('@radix-ui/')) return 'radix-ui';
          if (packageName.startsWith('@tauri-apps/')) return 'tauri';
          if (packageName === '@tanstack/react-virtual') return 'virtualization';
          return undefined;
        },
      },
    },
    chunkSizeWarningLimit: 500,
  },
})
