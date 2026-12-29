check-library-title = { home-check-library }
check-library-help = Compara las versiones citadas recientemente y comprueba los identificadores, los nombres y las copias gratuitas de esta biblioteca.
check-library-identifiers = Comprobando DOI e ISBN…
check-library-names = Consultando nombres más completos en ORCID…
check-library-free-copy = Copia gratuita de «{ $title }»
check-library-twice-keys = «{ $title }» está más de una vez en esta biblioteca: { $keys }
check-library-checked = { $changes ->
    [0] Sin cambios sugeridos
    [one] 1 cambio por revisar
    [many] { $changes } cambios por revisar
   *[other] { $changes } cambios por revisar
}, { $findings ->
    [0] { $part ->
        [0] no se encontró nada más.
       *[other] nada más en lo que se comprobó.
    }
    [one] 1 hallazgo más.
    [many] { $findings } hallazgos más.
   *[other] { $findings } hallazgos más.
}
check-library-never = Sin comprobar
check-library-today = { $part ->
    [0] Comprobada hoy
   *[other] Comprobada en parte hoy
}
check-library-days = { $part ->
    [0] { $count ->
        [one] Comprobada ayer
        [many] Comprobada hace { $count } días
       *[other] Comprobada hace { $count } días
    }
   *[other] { $count ->
        [one] Comprobada en parte ayer
        [many] Comprobada en parte hace { $count } días
       *[other] Comprobada en parte hace { $count } días
    }
}
