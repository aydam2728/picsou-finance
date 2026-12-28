import '@testing-library/jest-dom/vitest'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render } from '@testing-library/react'
import { AccountMark } from './AccountMark'

let logoFetchEnabled = true
vi.mock('@/features/budget/hooks', () => ({
  useBudgetSettings: () => ({ data: { logoFetchEnabled } }),
}))

let managedMember: number | null = null
vi.mock('@/lib/managed-member', () => ({ managedMemberId: () => managedMember }))

beforeEach(() => {
  logoFetchEnabled = true
  managedMember = null
})

describe('AccountMark for a provider known only by the icon of its site', () => {
  const account = { id: 7, type: 'SAVINGS' as const, provider: "Caisse d'Epargne", hasProviderIcon: true }

  it('shows the icon when logos are enabled', () => {
    const { container } = render(<AccountMark account={account} />)

    expect(container.querySelector('img')).toHaveAttribute('src', '/api/accounts/7/institution-logo?provider=Caisse+d%27Epargne')
  })

  it('asks again when the provider changes, even after a failed icon', () => {
    const { container, rerender } = render(<AccountMark account={{ ...account, provider: 'Binance' }} />)
    fireEvent.error(container.querySelector('img') as HTMLImageElement)
    rerender(<AccountMark account={{ ...account, provider: 'Kraken' }} />)

    expect(container.querySelector('img')).toHaveAttribute('src', '/api/accounts/7/institution-logo?provider=Kraken')
  })

  it('asks for the managed profile an admin is viewing', () => {
    managedMember = 3
    const { container } = render(<AccountMark account={{ ...account, provider: 'Kraken' }} />)

    expect(container.querySelector('img')).toHaveAttribute('src', '/api/accounts/7/institution-logo?provider=Kraken&memberId=3')
  })

  it('keeps the plain address for the bank behind a bridge', () => {
    const bridged = { ...account, provider: 'SimpleFIN', hasProviderIcon: false, institution: { name: 'Example Bank', hasLogo: true } }
    const { container } = render(<AccountMark account={bridged} />)

    expect(container.querySelector('img')).toHaveAttribute('src', '/api/accounts/7/institution-logo')
  })

  it('keeps the glyph and requests nothing while logos are disabled', () => {
    logoFetchEnabled = false
    const { container } = render(<AccountMark account={account} />)

    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('[data-account-mark="SAVINGS"]')).toBeInTheDocument()
  })

  it('falls back to the glyph when the icon does not load', () => {
    const { container } = render(<AccountMark account={account} />)
    fireEvent.error(container.querySelector('img') as HTMLImageElement)

    expect(container.querySelector('img')).toBeNull()
    expect(container.querySelector('[data-account-mark="SAVINGS"]')).toBeInTheDocument()
  })

  it('prefers the asset bundled for the provider', () => {
    const { container } = render(<AccountMark account={{ ...account, provider: 'BNP Paribas' }} />)

    expect(container.querySelector('img')).toHaveAttribute('src', '/providers/bnp-paribas.svg')
  })
})
