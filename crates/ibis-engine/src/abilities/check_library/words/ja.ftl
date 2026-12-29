check-library-title = { home-check-library }
check-library-help = 最近引用した版と比較し、このライブラリの識別子、名前、無料で入手できる文献を確認します。
check-library-identifiers = DOIとISBNを確認中…
check-library-names = ORCIDでより完全な氏名を検索中…
check-library-free-copy = 「{ $title }」の無料版
check-library-twice-keys = 「{ $title }」がこのライブラリに複数あります: { $keys }
check-library-checked = { $changes ->
    [0] 変更の提案はありません
   *[other] 確認する変更は { $changes } 件です
}。{ $findings ->
    [0] { $part ->
        [0] ほかに問題はありません。
       *[other] チェックした範囲では、ほかに問題はありません。
    }
   *[other] ほかに { $findings } 件見つかりました。
}
check-library-never = 未チェック
check-library-today = { $part ->
    [0] 今日チェック済み
   *[other] 今日一部をチェック済み
}
check-library-days = { $part ->
    [0] { $count ->
       *[other] { $count } 日前にチェック済み
    }
   *[other] { $count ->
       *[other] { $count } 日前に一部をチェック済み
    }
}
