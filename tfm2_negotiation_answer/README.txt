협상 답지 (tfm2_negotiation_answer) v0.1.8 — 게임 0.8.1
=====================================================
(English below)

재계약·영입·이적 협상에서 「얼마를 부르면 받아 줄까」를 짐작할 필요 없이 바로 보여 줍니다.
협상 밀당이 재미없는 분을 위한 모드입니다.

[1] 연봉
  - 협상 창의 「최소 X~Y 이상의 연봉을 원합니다」가 정확한 금액 하나로 바뀝니다.
    이 금액 이상을 제시하면 선수가 받아들입니다.
    (게임의 실제 판정: 제시 연봉 + 보너스 조항의 기대 가치 ≥ 요구액)
  - 협상 정보 칸에 「수락선 X 이상」이 나옵니다. 지금 고른 계약 기간·팀 내 위상과
    넣은 보너스 조항(경기 출전·승리·POG·리그 순위)까지 반영한 금액입니다.
  - 「협상 답 보기」 창에는 이 금액보다 낮게 부르면 협상이 깨지는 선도 나옵니다.
  - 협상 정보 칸 오른쪽 위의 「협상 답 보기」를 누르면 자세한 창이 열립니다.
    창 밖(어두운 부분)을 누르거나, X 또는 「협상 답 닫기」를 누르면 닫힙니다.
    · 계약 1~5년 × 팀 내 위상(핵심·주요·주전·후보·유망주) 모든 조합의 수락선 표
    · 보너스 1만원을 위상별로 연봉 얼마로 쳐 주는지 (출전 > 승리 > POG 순으로 크고, 리그 순위는 등수별)
    · 「수락선 X − 보너스(Y) = Z」 와 오른쪽 아래 「최종 하한 Z」
  - 게임 문구의 금액은 반올림돼 보일 수 있습니다. 모드가 보여 주는 금액은 올림이라 그대로 내면 됩니다.

[2] 이적료 (AI 구단 소속 선수에게 제안할 때)
  - 「요구할 것으로 예상되는 이적료」 자리: 지금 이 금액 이상을 제안하면 바로 받아들이는 선
  - 「스카우터는 협상을 이어 가면 약 X 선까지 내려올 것」 자리: 끝까지 협상하면 받아들이는 하한
  - 판매 구단은 첫 제안 → 둘째 제안 → 셋째 제안부터 하한 순으로 내려옵니다.
    역제안을 받으면 창을 다시 열어 새 수락선을 확인하세요.
  - 스카우터가 없어도 하한이 보입니다.
  - 앞으로 몇 번 더 제안할 수 있는지, 얼마보다 낮게 부르면 협상이 깨지는지도 나옵니다.
    깨지면 7일 동안 다시 제안할 수 없습니다.
  - 구단의 세 번째 역제안은 「최종 제안」입니다. 그다음 네 번째 제안이 마지막이고,
    하한보다 조금이라도 낮으면 바로 깨집니다.
  - 협상 정보 칸에 「수락선 X 이상 · 하한 Y」가 나옵니다. 분할 지급·재이적 조항을 넣으면
    그 조항을 반영한 금액으로 바뀝니다. 「협상 답 보기」 창에는 조항별로 필요한 이적료가 나옵니다.
    (판매 구단은 분할 지급 12·24·36개월을 이적료의 97·93·88%로 보고, 재이적 p%는 0.3p%를 더해서 봅니다)

[3] 언어·통화
  - 모드 문구는 게임 언어를 따라갑니다: 한국어면 한국어, 그 밖의 언어면 영어.
  - 금액은 게임 설정의 통화(원·달러·유로·엔 등)와 단위 표기를 그대로 따릅니다.
    올림도 그 통화의 표시 자리에서 하므로, 달러로 봐도 보이는 금액 그대로 내면 됩니다.
  - 원이 아닌 통화에서는 보너스 환산을 「×배수」로 보여 줍니다(보너스 1당 연봉 몇으로 쳐 주는지).

주의
  - 금액은 「지금」 기준입니다. 답은 며칠 뒤에 오고, 그사이 다른 구단의 제안·날짜·시즌이 바뀌면
    금액이 조금 달라질 수 있습니다.
  - 세이브를 불러온 직후나 그날 오전에는 게임 자체가 하한을 아직 정하지 않아 아무것도 표시되지 않을 수
    있습니다. 시간을 조금 진행한 뒤 다시 열어 보세요.
  - 이적 시장 마감 2일 전부터는 판매 구단이 곧바로 하한을 부르는데, 모드는 마감일을 몰라
    첫 제안의 수락선에는 이 경우를 반영하지 못합니다(구단이 「최종」을 부른 뒤에는 맞게 나옵니다).
  - 다른 구단과 경쟁 입찰 중이면 실제 하한이 표시보다 조금 높을 수 있습니다.
  - 두 번째 제안부터 하한의 30% 미만을 제시하면 협상이 결렬됩니다(게임 원래 규칙).
  - 보너스 금액을 「직접 입력」하면 그 금액은 수락선에 반영되지 않습니다. 목록에서 고른 금액만 반영됩니다.
  - Transfer & Salary Rework(tfm2_salary_rework)와 같이 써도 됩니다. 그 모드가 바꾼 금액이 그대로 보입니다.

설정
  모드 폴더의 tfm2_negotiation_answer.cfg (첫 실행 때 생성 · 고친 뒤 게임 재시작)
    salary_exact     연봉 범위를 금액 하나로
    salary_table     연봉 수락선 한 줄과 「협상 답 보기」 창(수락표·보너스)
    fee_answer       이적료 수락선·하한과 「협상 답 보기」 창(조항별 금액)
    deal_firm_number 하한이 높아도 「거의 물러서지 않을 것」 대신 금액 표시

설치: mods\tfm2_negotiation_answer\ 에 dll 과 mod.mod_info 를 넣고 게임 모드 메뉴에서 켭니다.
게임 0.8.1 전용입니다. 다른 버전에서는 게임이 모드를 끄고, 모드도 시작할 때 게임 코드를 확인해
맞지 않는 부분은 건드리지 않습니다. 로그: 모드 폴더의 tfm2_negotiation_answer.txt


Negotiation Answer (tfm2_negotiation_answer) v0.1.8 — game 0.8.1
=================================================================

Shows exactly what a player or a selling club will accept in re-sign, recruitment and transfer
negotiations, so you don't have to guess.

[1] Salary
  - The game's "expects a minimum salary of X~Y" becomes one exact amount. Offer at least that and
    the player accepts. (The game's real check: offered salary + expected value of bonus clauses >= demand)
  - The Negotiation Info box shows "Accepted at X or more" for the contract length, squad status and
    bonus clauses (match played / won / POG / league rank) you have picked right now.
  - "Show answer" (top right of the Negotiation Info box) opens a detail window. Click outside it,
    X, or "Hide answer" to close it.
      - acceptance line for every contract length (1-5 yrs) x squad status
      - how much salary each bonus is worth, per squad status
      - the amount below which the talks break down
      - "Line X - bonus (Y) = Z" and "Minimum Z" at the bottom right
  - The game's own text may round amounts. The mod always rounds UP, so you can offer exactly what it shows.

[2] Transfer fee (when bidding for a player of an AI club)
  - "expected to demand a transfer fee of approximately X": the fee accepted right now
  - "would come down to about X if you keep negotiating": the floor accepted if you keep negotiating
  - The selling club comes down offer by offer: 1st offer -> 2nd offer -> floor from the 3rd offer.
    After a counter-offer, reopen the window to see the new line.
  - The floor is shown even without a scout.
  - It also shows how many offers you have left and the amount below which the talks break down.
    After a breakdown you can't bid for that player again for 7 days.
  - The club's 3rd counter-offer is its "final offer". Your 4th bid is the last one:
    anything below the floor ends the talks.
  - Installment and sell-on clauses are taken into account; "Show answer" lists the fee needed with each clause.
    (The club values 12/24/36-month installments at 97/93/88% and adds 0.3p% for a p% sell-on clause)

[3] Language and currency
  - The mod's text follows the game language: Korean in Korean, English in every other language.
  - Amounts follow the game's currency setting (won, dollar, euro, yen, ...) and its number format.
    Rounding up is done in that currency, so the amount you see is safe to offer.
  - In currencies other than won, bonus values are shown as a multiplier (salary worth per 1 of bonus).

Notes
  - Amounts are for "now". Answers come days later; other clubs' bids, the date or the season can shift them a little.
  - Right after loading a save, or early in the day, the game may not have set the floor yet and nothing is shown.
    Advance time a little and reopen the window.
  - Two days before the transfer window closes the club goes straight to its floor; the mod doesn't know the
    deadline and can't reflect this for your first bid (it is right once the club has made its final offer).
  - During a bidding war with other clubs the real floor can be a bit higher.
  - From the 2nd offer, offering under 30% of the floor ends the talks (game rule).
  - Bonus amounts typed with "Direct Input" are not counted; only amounts picked from the list are.

Settings: tfm2_negotiation_answer.cfg in the mod folder (created on first run; restart the game after editing).
Install: put the dll and mod.mod_info in mods\tfm2_negotiation_answer\ and enable it in the game's mod menu.
Game 0.8.1 only. Log: tfm2_negotiation_answer.txt in the mod folder.
