import * as React from "react"

import * as PopoverPrimitive from "@radix-ui/react-popover"

import { cn } from "@/lib/dom/utils"

const Popover = PopoverPrimitive.Root

const PopoverTrigger = PopoverPrimitive.Trigger

const PopoverAnchor = PopoverPrimitive.Anchor

const surfaceTokens = [
  '--bg', '--surface', '--surface-raised', '--surface-sunken', '--surface-overlay',
  '--border-subtle', '--border-default', '--border-strong', '--text-primary',
  '--text-secondary', '--text-tertiary', '--text-muted', '--accent', '--accent-hover',
  '--accent-muted', '--accent-fg', '--ring',
  '--c-bg', '--c-surface', '--c-surface-raised', '--c-surface-sunken', '--c-surface-overlay',
  '--c-border-subtle', '--c-border-default', '--c-border-strong', '--c-text-primary',
  '--c-text-secondary', '--c-text-tertiary', '--c-text-muted', '--c-accent', '--c-accent-hover',
  '--c-accent-muted', '--c-accent-fg', '--c-ring',
]

interface ScopedThemeAttrs {
  'data-theme'?: string
  'data-preset'?: string
  'data-contrast'?: string
  'data-density'?: string
}

function readScopedThemeAttrs(element: HTMLElement): ScopedThemeAttrs {
  const closestAttr = (attr: string): string | undefined =>
    element.closest(`[${attr}]`)?.getAttribute(attr) ??
    document.documentElement.getAttribute(attr) ??
    undefined
  return {
    'data-theme': closestAttr('data-theme'),
    'data-preset': closestAttr('data-preset'),
    'data-contrast': closestAttr('data-contrast'),
    'data-density': closestAttr('data-density'),
  }
}

const PopoverContent = React.forwardRef<
  React.ElementRef<typeof PopoverPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof PopoverPrimitive.Content> & {
    /** Keep scoped theme tokens when a surface has its own palette. */
    portalContainer?: HTMLElement | null;
    /** Inherit a palette while keeping the portal outside layout containment. */
    inheritThemeFrom?: HTMLElement | null;
  }
>(({ className, align = "center", sideOffset = 6, portalContainer, inheritThemeFrom, style, ...props }, ref) => {
  const [tokens, setTokens] = React.useState<React.CSSProperties>({})
  const [themeAttrs, setThemeAttrs] = React.useState<ScopedThemeAttrs>({})

  React.useLayoutEffect(() => {
    if (!inheritThemeFrom) {
      setTokens({})
      setThemeAttrs({})
      return
    }
    const update = () => {
      setThemeAttrs(readScopedThemeAttrs(inheritThemeFrom))
      const computed = getComputedStyle(inheritThemeFrom)
      const next: Record<string, string> = {}
      for (const token of surfaceTokens) {
        const value = computed.getPropertyValue(token).trim()
        if (value) next[token] = value
      }
      setTokens(next as React.CSSProperties)
    }
    update()
    const observer = new MutationObserver(update)
    const attrs = ['class', 'data-theme', 'data-preset', 'data-contrast', 'data-density', 'style']
    observer.observe(document.documentElement, { attributes: true, attributeFilter: attrs })
    observer.observe(inheritThemeFrom, { attributes: true, attributeFilter: attrs })
    return () => observer.disconnect()
  }, [inheritThemeFrom])

  return (
    <PopoverPrimitive.Portal container={portalContainer}>
      <PopoverPrimitive.Content
        ref={ref}
        align={align}
        sideOffset={sideOffset}
        {...themeAttrs}
        style={{ ...tokens, ...style }}
        className={cn(
          "surface-pop z-[var(--z-popover)] w-72 rounded-xl bg-surface-overlay p-4 text-sm text-text-primary shadow-lg outline-hidden",
          className
        )}
        {...props}
      />
    </PopoverPrimitive.Portal>
  )
})
PopoverContent.displayName = PopoverPrimitive.Content.displayName

export { Popover, PopoverTrigger, PopoverAnchor, PopoverContent }
