import { cn } from "@chord/com.npmjs.utils-cn";
import { Button as HeroButton } from "@heroui/react/button";
import type { ComponentProps } from "react";

const variants = {
  default: "primary",
  outline: "outline",
  secondary: "secondary",
  ghost: "ghost",
  destructive: "danger-soft",
  link: "ghost",
} as const;
const sizes = {
  default: "h-8 px-2.5",
  sm: "h-7 px-2.5 text-[0.8rem]",
  lg: "h-9 px-3",
  "icon-sm": "size-7 p-0",
} as const;
type ButtonProps = Omit<ComponentProps<typeof HeroButton>, "variant" | "size" | "className"> & {
  variant?: keyof typeof variants;
  size?: keyof typeof sizes;
  disabled?: boolean;
  className?: string;
};

/** Chord's compact desktop sizing on HeroUI's accessible button. */
function Button({
  className,
  variant = "default",
  size = "default",
  disabled,
  isDisabled,
  ...props
}: ButtonProps) {
  return (
    <HeroButton
      {...props}
      data-slot="button"
      data-variant={variant}
      variant={variants[variant]}
      size="sm"
      isIconOnly={size === "icon-sm"}
      isDisabled={disabled ?? isDisabled}
      className={cn(
        "gap-1.5 rounded-lg",
        sizes[size],
        variant === "link" && "text-primary underline-offset-4 hover:underline",
        className,
      )}
    />
  );
}
export { Button };
