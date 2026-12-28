import { useState } from 'react'
import {
  Bank,
  Buildings,
  ChartLineUp,
  Coins,
  CreditCard,
  CurrencyBtc,
  HandCoins,
  PiggyBank,
  Receipt,
  UsersThree,
  Wallet,
  type Icon as PhosphorIcon,
} from '@phosphor-icons/react'
import { ASSET_GROUP_OF, type AssetGroup } from '@/features/accounts/asset-groups'
import { useInstitutionLogoUrl } from '@/features/accounts/hooks'
import { PROPERTY_KIND_ICONS } from '@/lib/property-icons'
import { logoKeyUrl, providerLogoUrl } from '@/lib/provider-logos'
import { cn } from '@/lib/utils'
import type { Account, AccountType } from '@/types/api'

/**
 * The mark of an account with no logo: what kind of money it holds, never a colour of its own.
 * The positions card draws a holding without a mark the same way.
 */
export const GROUP_ICON: Record<AssetGroup, PhosphorIcon> = {
  CHECKING: Bank,
  SAVINGS: PiggyBank,
  STOCKS: ChartLineUp,
  CRYPTO: CurrencyBtc,
  METALS: Coins,
  REAL_ESTATE: Buildings,
  CROWDFUNDING: UsersThree,
  RECEIVABLES: HandCoins,
  OTHER: Wallet,
  DEBTS: Receipt,
}
const TYPE_ICON: Partial<Record<AccountType, PhosphorIcon>> = {
  CREDIT_CARD: CreditCard,
}

/** What the mark reads: a deleted or a shared account carries less than a full one. */
type MarkedAccount = Pick<Account, 'id' | 'type'> &
  Partial<Pick<Account, 'provider' | 'logoKey' | 'logoUrl' | 'institution' | 'hasProviderIcon' | 'realEstate'>>

/**
 * The account's logo when it has one: the key the member picked, the connector's logo, the
 * brand asset bundled for its provider, then the opt-in icon of the bank behind a bridge or of
 * the provider's site. Otherwise a neutral disc with the kind of property or the family of the
 * account. The old cards fell back to the account's own colour, a hue that meant nothing. `sm`
 * stands beside a name on a single line.
 */
export function AccountMark({ account, size = 'md' }: { account: MarkedAccount; size?: 'sm' | 'md' }) {
  const institutionLogoUrl = useInstitutionLogoUrl()
  // The address that failed, not a flag: a flag would latch, and hide a logo that arrives later
  // (a backfilled bank logo, a new logo key) behind the glyph for good.
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const disc = size === 'sm' ? 'size-8' : 'size-10'
  const kind = account.type === 'REAL_ESTATE' ? (account.realEstate?.propertyKind ?? null) : null
  const src = kind
    ? null
    : (logoKeyUrl(account.logoKey) ??
      account.logoUrl ??
      providerLogoUrl(account.provider) ??
      institutionLogoUrl(account))

  if (src && src !== failedSrc) {
    return (
      <span className={cn('flex shrink-0 items-center justify-center overflow-hidden rounded-full border border-border bg-white', disc)}>
        <img src={src} alt="" className="size-full object-contain p-1" onError={() => setFailedSrc(src)} />
      </span>
    )
  }
  const Glyph = kind ? PROPERTY_KIND_ICONS[kind] : (TYPE_ICON[account.type] ?? GROUP_ICON[ASSET_GROUP_OF[account.type]])
  return (
    <span
      aria-hidden
      className={cn('flex shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground', disc)}
    >
      <Glyph className={size === 'sm' ? 'size-4' : 'size-5'} data-account-mark={kind ?? account.type} />
    </span>
  )
}
