import type {
  DraggableAttributes,
  DraggableSyntheticListeners,
} from '@dnd-kit/core'
import { Box, ButtonBase, Typography, alpha } from '@mui/material'
import type { CSSProperties, ReactNode } from 'react'
import { useMatch, useNavigate, useResolvedPath } from 'react-router'

import { useVerge } from '@/hooks/use-app-config'

interface SortableProps {
  setNodeRef?: (element: HTMLElement | null) => void
  attributes?: DraggableAttributes
  listeners?: DraggableSyntheticListeners
  style?: CSSProperties
  isDragging?: boolean
  disabled?: boolean
}

interface Props {
  to: string
  children: string
  icon: ReactNode[]
  sortable?: SortableProps
}

export const DockItem = (props: Props) => {
  const { to, children, icon, sortable } = props
  const { verge } = useVerge()
  const { menu_icon } = verge ?? {}
  const navCollapsed = verge?.collapse_navbar ?? false
  const resolved = useResolvedPath(to)
  const match = useMatch({ path: resolved.pathname, end: true })
  const navigate = useNavigate()

  const effectiveMenuIcon =
    navCollapsed && menu_icon === 'disable' ? 'monochrome' : menu_icon

  const { setNodeRef, attributes, listeners, style, isDragging, disabled } =
    sortable ?? {}

  const draggable = Boolean(sortable) && !disabled
  const dragHandleProps = draggable
    ? { ...(attributes ?? {}), ...(listeners ?? {}) }
    : undefined

  const showIcon = effectiveMenuIcon !== 'disable'
  const showLabel = !navCollapsed

  return (
    <Box
      ref={setNodeRef}
      style={style}
      className="flux-dock__item"
      sx={[
        {
          display: 'flex',
          transformOrigin: 'bottom center',
          willChange: 'transform',
          backfaceVisibility: 'hidden',
          WebkitFontSmoothing: 'antialiased',
          transition: 'transform .16s cubic-bezier(.2,.8,.2,1)',
        },
        isDragging ? { opacity: 0.78, zIndex: 10, transition: 'none' } : {},
      ]}
    >
      <ButtonBase
        {...(dragHandleProps ?? {})}
        onClick={() => navigate(to)}
        title={navCollapsed ? children : undefined}
        aria-label={children}
        aria-current={match ? 'page' : undefined}
        sx={[
          {
            position: 'relative',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: '4px',
            px: showLabel ? 1.6 : 1.35,
            py: showLabel ? 0.75 : 1,
            borderRadius: '12px',
            cursor: draggable ? 'grab' : 'pointer',
            overflow: 'hidden',
            backfaceVisibility: 'hidden',
            transform: 'translate3d(0, 0, 0)',
            transition:
              'background-color .18s ease, color .18s ease, transform .18s ease, box-shadow .18s ease',
            '&::after': {
              content: '""',
              position: 'absolute',
              left: '50%',
              bottom: '4px',
              width: 4,
              height: 4,
              borderRadius: 999,
              opacity: match ? 1 : 0,
              transform: 'translateX(-50%)',
              transition: 'opacity .18s ease, background-color .18s ease',
            },
            '&:active': {
              ...(draggable ? { cursor: 'grabbing' } : {}),
              transform: 'translateY(1px) scale(0.98)',
            },
            '&.Mui-focusVisible': {
              boxShadow: 'var(--ultra-focus, var(--app-focus-ring))',
            },
          },
          ({ palette }) => ({
            color: match ? palette.primary.main : palette.text.secondary,
            backgroundColor: match
              ? alpha(palette.primary.main, 0.1)
              : 'transparent',
            boxShadow: match
              ? `inset 0 0 0 1px ${alpha(palette.primary.main, 0.14)}`
              : 'none',
            '&::after': {
              backgroundColor: match
                ? palette.primary.main
                : alpha(palette.text.secondary, 0.34),
            },
            '&:hover': {
              color: match ? palette.primary.main : palette.text.primary,
              backgroundColor: match
                ? alpha(palette.primary.main, 0.14)
                : alpha(palette.text.primary, 0.045),
              boxShadow: 'none',
              transform: 'translateY(-1px)',
            },
          }),
        ]}
      >
        {showIcon && (
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              transform: 'translate3d(0, 0, 0)',
              backfaceVisibility: 'hidden',
              '& svg': {
                width: 20,
                height: 20,
                fontSize: 20,
                shapeRendering: 'geometricPrecision',
                textRendering: 'geometricPrecision',
                transform: 'translate3d(0, 0, 0)',
                backfaceVisibility: 'hidden',
              },
            }}
          >
            {effectiveMenuIcon === 'colorful' ? icon[1] : icon[0]}
          </Box>
        )}
        {showLabel && (
          <Typography
            sx={{
              fontSize: 10.5,
              fontWeight: 650,
              letterSpacing: '0.01em',
              lineHeight: 1,
              whiteSpace: 'nowrap',
              textRendering: 'geometricPrecision',
              WebkitFontSmoothing: 'antialiased',
              backfaceVisibility: 'hidden',
            }}
          >
            {children}
          </Typography>
        )}
      </ButtonBase>
    </Box>
  )
}
