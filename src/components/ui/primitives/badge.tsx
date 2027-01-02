import * as React from "react"

import { cva, type VariantProps } from "class-variance-authority"

import { cn } from "@/lib/dom/utils"

const badgeVariants = cva(
  "inline-flex items-center rounded-md border px-2 py-0.5 text-xs font-medium leading-tight focus:outline-hidden focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
  {
    variants: {
      variant: {
        default:
          "border-transparent bg-accent-muted text-accent",
        accent:
          "border-transparent bg-accent-muted text-accent",
        neutral:
          "border-border-subtle bg-surface-raised text-text-secondary",
        secondary:
          "border-transparent bg-surface-raised text-text-primary",
        success:
          "border-transparent bg-success-muted text-success-fg",
        warning:
          "border-transparent bg-warning-muted text-warning-fg",
        danger:
          "border-transparent bg-danger-muted text-danger-fg",
        destructive:
          "border-transparent bg-danger-muted text-danger-fg",
        outline: "border-border-subtle text-text-secondary",
      },
    },
    defaultVariants: {
      variant: "neutral",
    },
  }
)

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

function Badge({ className, variant, ...props }: BadgeProps) {
  return (
    <span className={cn(badgeVariants({ variant }), className)} {...props} />
  )
}

export { Badge, badgeVariants }
