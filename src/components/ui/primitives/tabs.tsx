import * as React from "react"

import * as TabsPrimitive from "@radix-ui/react-tabs"

import { cn } from "@/lib/dom/utils"

export type TabsVariant = "pill" | "underline"

interface TabIndicatorRect {
  x: number
  y: number
  width: number
  height: number
  animate: boolean
}

const TabsVariantContext = React.createContext<TabsVariant>("pill")

export interface TabsProps
  extends React.ComponentPropsWithoutRef<typeof TabsPrimitive.Root> {
  /** Visual treatment propagated to child `TabsList` and `TabsTrigger` elements. */
  variant?: TabsVariant
}

const Tabs = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Root>,
  TabsProps
>(({ variant = "pill", ...props }, ref) => (
  <TabsVariantContext.Provider value={variant}>
    <TabsPrimitive.Root ref={ref} {...props} />
  </TabsVariantContext.Provider>
))
Tabs.displayName = TabsPrimitive.Root.displayName

export interface TabsListProps
  extends React.ComponentPropsWithoutRef<typeof TabsPrimitive.List> {
  /** Override the visual variant for this tab bar and its triggers. */
  variant?: TabsVariant
}

const TabsList = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.List>,
  TabsListProps
>(({ className, variant: variantProp, children, ...props }, ref) => {
  const contextVariant = React.useContext(TabsVariantContext)
  const variant = variantProp ?? contextVariant
  const listRef = React.useRef<HTMLDivElement | null>(null)
  const hasMeasuredRef = React.useRef(false)
  const activeTabRef = React.useRef<HTMLElement | null>(null)
  const [indicator, setIndicator] = React.useState<TabIndicatorRect | null>(null)

  const setComposedRef = React.useCallback(
    (node: HTMLDivElement | null) => {
      listRef.current = node
      if (typeof ref === "function") {
        ref(node)
      } else if (ref) {
        ref.current = node
      }
    },
    [ref],
  )

  const measure = React.useCallback((shouldAnimate: boolean) => {
    const list = listRef.current
    const activeTab = list?.querySelector<HTMLElement>('[role="tab"][data-state="active"]') ?? null
    if (!list || !activeTab) {
      activeTabRef.current = null
      hasMeasuredRef.current = false
      setIndicator((prev) => (prev === null ? prev : null))
      return
    }

    // Layout offsets, not screen rectangles: the list is the tab's offset parent,
    // and a dialog still scaling in would shrink every rectangle.
    const { offsetLeft: x, offsetTop: y, offsetWidth: width, offsetHeight: height } = activeTab
    if (width <= 0 || height <= 0) {
      hasMeasuredRef.current = false
      setIndicator((prev) => (prev === null ? prev : null))
      return
    }

    const tabChanged = activeTabRef.current !== null && activeTabRef.current !== activeTab
    activeTabRef.current = activeTab
    const animate = (shouldAnimate || tabChanged) && hasMeasuredRef.current
    hasMeasuredRef.current = true

    const next: TabIndicatorRect = { x, y, width, height, animate }

    setIndicator((prev) => {
      if (prev === null) return next
      return prev.x === next.x &&
        prev.y === next.y &&
        prev.width === next.width &&
        prev.height === next.height &&
        prev.animate === next.animate
        ? prev
        : next
    })
  }, [])

  const prevVariantRef = React.useRef<TabsVariant>(variant)

  React.useLayoutEffect(() => {
    if (prevVariantRef.current !== variant) {
      prevVariantRef.current = variant
      hasMeasuredRef.current = false
    }
    measure(false)
  }, [measure, variant])

  React.useEffect(() => {
    const list = listRef.current
    if (!list) return

    const onResize = () => measure(false)
    let resizeObserver: ResizeObserver | null = null
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(onResize)
      resizeObserver.observe(list)
    }

    let mutationObserver: MutationObserver | null = null
    if (typeof MutationObserver !== "undefined") {
      mutationObserver = new MutationObserver(() => measure(true))
      mutationObserver.observe(list, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ["data-state"],
      })
    }

    return () => {
      resizeObserver?.disconnect()
      mutationObserver?.disconnect()
    }
  }, [measure])

  return (
    <TabsVariantContext.Provider value={variant}>
      <TabsPrimitive.List
        ref={setComposedRef}
        data-variant={variant}
        data-indicator-active={indicator ? "true" : undefined}
        className={cn(
          "relative",
          variant === "underline"
            ? "inline-flex items-center gap-5 border-b border-border-subtle bg-transparent p-0 text-text-tertiary"
            : "inline-flex h-8 items-center justify-center gap-0.5 rounded-lg border border-border-subtle bg-surface-sunken p-[3px] text-text-tertiary",
          className
        )}
        {...props}
      >
        {indicator && (
          <span
            aria-hidden="true"
            data-testid="tabs-active-indicator"
            className={cn(
              "pointer-events-none absolute left-0 top-0 z-0",
              variant === "underline"
                ? "h-[2px] rounded-full bg-accent"
                : "rounded-md bg-surface shadow-sm ring-1 ring-border-subtle",
              indicator.animate &&
                "transition-[transform,width] duration-fast ease-out motion-reduce:transition-none"
            )}
            style={{
              width: `${indicator.width}px`,
              height: variant === "underline" ? undefined : `${indicator.height}px`,
              // Tab bars may wrap, so the underline follows its tab's own row.
              transform: `translate(${indicator.x}px, ${
                variant === "underline" ? indicator.y + indicator.height - 2 : indicator.y
              }px)`,
            }}
          />
        )}
        {children}
      </TabsPrimitive.List>
    </TabsVariantContext.Provider>
  )
})
TabsList.displayName = TabsPrimitive.List.displayName

export interface TabsTriggerProps
  extends React.ComponentPropsWithoutRef<typeof TabsPrimitive.Trigger> {
  /** Override the visual variant for this trigger. */
  variant?: TabsVariant
}

const TabsTrigger = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Trigger>,
  TabsTriggerProps
>(({ className, variant: variantProp, ...props }, ref) => {
  const contextVariant = React.useContext(TabsVariantContext)
  const variant = variantProp ?? contextVariant

  return (
    <TabsPrimitive.Trigger
      ref={ref}
      data-variant={variant}
      className={cn(
        "relative z-[1] inline-flex items-center justify-center gap-1.5 whitespace-nowrap text-ui font-medium focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
        variant === "underline"
          ? "-mb-px h-9 rounded-none border-b-2 border-transparent px-0.5 pb-2 pt-1.5 transition-colors duration-fast hover:text-text-primary focus-visible:rounded-sm data-[state=active]:border-accent data-[state=active]:text-text-primary"
          : "h-full rounded-md px-3 transition-[background-color,color,box-shadow] duration-fast hover:text-text-primary data-[state=active]:bg-surface data-[state=active]:text-text-primary data-[state=active]:shadow-sm data-[state=active]:ring-1 data-[state=active]:ring-border-subtle",
        className
      )}
      {...props}
    />
  )
})
TabsTrigger.displayName = TabsPrimitive.Trigger.displayName

const TabsContent = React.forwardRef<
  React.ElementRef<typeof TabsPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof TabsPrimitive.Content>
>(({ className, ...props }, ref) => (
  <TabsPrimitive.Content
    ref={ref}
    className={cn(
      "mt-2 focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-bg",
      className
    )}
    {...props}
  />
))
TabsContent.displayName = TabsPrimitive.Content.displayName

export { Tabs, TabsList, TabsTrigger, TabsContent }
