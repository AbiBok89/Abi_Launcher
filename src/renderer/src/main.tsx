import './abiBridge'
import { Deck } from './components/Deck'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import './styles/theme.css'
import './styles/plus.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
    <Deck />
  </StrictMode>
)
